use super::*;
use aetherflow_headless::document::Key;
#[cfg(test)] use aetherflow_headless::document::Track;

use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
type PendingGizmoPreview = mpsc::Receiver<(
    u64,
    u64,
    u8,
    String,
    Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>,
)>;
#[derive(Default)]
pub struct State {
    pub rotate: bool,
    pub scale: bool,
    pub combined: bool,
    pub(super) curve_points: super::mograph_spatial::CurvePointSelection,
    drag: Option<Drag>,
    inspector: Option<InspectorObjectDraft>,
    instance_array:Option<InstanceArrayDraft>,
    deform_binding: Option<DeformBinding>,
    deform_drag: Option<DeformDrag>,
    field_drag: Option<FieldDrag>,
    volume_drag: Option<VolumeDrag>,
    known_release: Option<KnownGizmoRelease>,
    serial: u64,
    preview_generation: Arc<AtomicU64>,
    // Only a successfully presented texture owns preview_key. Submission
    // and display identity are deliberately separate.
    preview_key: String,
    attempted_key: String,
    preview_view: Option<u8>,
    release_bridge: Option<ReleaseBridge>,
    pending_key: Option<String>,
    preview: Option<NativePreviewTexture>,
    pending: Option<PendingGizmoPreview>,
}
impl State {
    pub(super) fn is_dragging(&self)->bool {self.drag.is_some()||self.inspector.is_some()||self.deform_drag.is_some()||self.field_drag.is_some()||self.volume_drag.is_some()||self.instance_array.is_some()}
    fn invalidate_preview(&mut self) {
        self.preview_generation.fetch_add(1, AtomicOrdering::AcqRel);
        self.pending_key = None;
        self.preview_key.clear();
        self.attempted_key.clear();
        self.preview_view=None;
        self.release_bridge=None;
    }
    fn result_belongs_to_gesture(&self,serial:u64,generation:u64)->bool{
        self.is_dragging() && self.serial==serial
            && self.preview_generation.load(AtomicOrdering::Acquire)==generation
    }

    pub(super) fn take_preview(&mut self) -> Option<NativePreviewTexture> {
        self.invalidate_preview();
        self.preview.take()
    }

    #[cfg(test)]
    pub(super) fn set_preview_for_test(&mut self, preview: Option<NativePreviewTexture>) {
        self.preview = preview;
    }
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct FieldBinding{owner:String,field:String}
#[derive(Clone,Copy,Debug,PartialEq)]
struct FieldValues{center:[f64;3],extent:f64,rotation:f64}
impl FieldValues{
    fn read(m:&aetherflow_headless::modifiers::Modifier,t:Time)->Option<Self>{
        let spatial=matches!(m.node,Some(aetherflow_headless::mograph::Node::Field(aetherflow_headless::mograph::Field::Spherical)));
        let linear=matches!(m.node,Some(aetherflow_headless::mograph::Node::Field(aetherflow_headless::mograph::Field::Linear)));
        let v=Self{center:[m.value("x",t).ok()?,m.value("y",t).ok()?,if spatial{m.value("z",t).ok()?}else{0.}],extent:m.value("extent",t).ok()?,rotation:if linear{m.value("rotation",t).ok()?}else{0.}};
        (v.center.iter().all(|x|x.is_finite())&&v.extent.is_finite()&&v.extent>0.).then_some(v)
    }
}
#[derive(Clone)]
enum FieldHandle{Center{axes:[Vec2;3],depth:bool},Radius{derivative:Vec2,axis:usize,sign:f64},Rotation{derivative:Vec2}}
struct FieldDrag{binding:FieldBinding,session:u64,revision:u64,frame:i64,time:Time,view:u8,start:egui::Pos2,base:FieldValues,draft:FieldValues,handle:FieldHandle}
impl FieldDrag{
    fn update(&mut self,pointer:egui::Pos2){
        let delta=pointer-self.start;let mut next=self.base;
        match self.handle{
            FieldHandle::Center{axes,depth}=>{
                if depth{
                    let a=axes[2];if a.length_sq()>1e-5{next.center[2]+=(delta.dot(a)/a.length_sq())as f64;}
                    else{let scale=axes[0].length().max(axes[1].length());if scale>1e-5{next.center[2]-=(delta.y/scale)as f64;}}
                }else{
                    let a=axes.iter().map(|v|v.x*v.x).sum::<f32>();let b=axes.iter().map(|v|v.y*v.y).sum::<f32>();
                    let c=axes.iter().map(|v|v.x*v.y).sum::<f32>();let det=a*b-c*c;
                    if det>1e-12{let q=egui::vec2((b*delta.x-c*delta.y)/det,(a*delta.y-c*delta.x)/det);
                        for i in 0..3{next.center[i]+=q.dot(axes[i])as f64;}}
                }
            }
            FieldHandle::Radius{derivative,..}=>if derivative.length_sq()>1e-8{next.extent+=(delta.dot(derivative)/derivative.length_sq())as f64;},
            FieldHandle::Rotation{derivative}=>if derivative.length_sq()>1e-8{next.rotation+=(delta.dot(derivative)/derivative.length_sq())as f64;},
        }
        next.center=next.center.map(|x|x.clamp(-100000.,100000.));next.extent=next.extent.clamp(0.001,100000.);next.rotation=next.rotation.clamp(-36000.,36000.);
        if next.center.iter().all(|x|x.is_finite())&&next.extent.is_finite()&&next.rotation.is_finite(){self.draft=next;}
    }
}
fn apply_field_values(layer:&mut Layer,binding:&FieldBinding,base:FieldValues,next:FieldValues,time:Time)->bool{
    if layer.id!=binding.owner{return false;}
    let Some(m)=layer.modifiers.iter_mut().find(|m|m.id==binding.field&&m.enabled&&matches!(m.node,Some(aetherflow_headless::mograph::Node::Field(_))))else{return false;};
    for (name,a,b) in [("x",base.center[0],next.center[0]),("y",base.center[1],next.center[1]),("z",base.center[2],next.center[2]),("extent",base.extent,next.extent),("rotation",base.rotation,next.rotation)]{
        if a==b||name=="z"&&!layer.scene_3d||!aetherflow_headless::mograph::parameter(m,name){continue;}
        if let Some(track)=m.tracks.iter_mut().find(|t|t.property==name){
            if let Some(key)=track.keys.iter_mut().find(|k|k.time.compare(time).is_eq()){key.value=serde_json::json!(b);}
            else{track.keys.push(Key{time,value:serde_json::json!(b),tangents:None});track.keys.sort_by(|a,b|a.time.compare(b.time));}
        }else{m.values.insert(name.into(),b);}
    }
    true
}
use aetherflow_headless::volume_graph::{Owner as VolumeOwner,WorldTransform as VolumeWorld};
#[derive(Clone)]
enum VolumeHandle {
    Move{axis:usize,direction:Vec2,ppu:f32},
    Scale{axis:usize,direction:Vec2},
    Rotate{axis:usize,ring:Vec<egui::Pos2>,previous:f64,accumulated:f64},
}
struct VolumeDrag {
    owner:VolumeOwner, session:u64, revision:u64, frame:i64, time:Time, view:u8,
    start:egui::Pos2, base:VolumeWorld, draft:VolumeWorld, handle:VolumeHandle, precision:f64,
}
fn volume_rotate(mut p:[f64;3],rotation:[f64;3],first:usize)->[f64;3]{
    for k in first..3 {let(a,b)=[(1,2),(2,0),(0,1)][k];let(sn,cs)=rotation[k].to_radians().sin_cos();
        (p[a],p[b])=(cs*p[a]-sn*p[b],sn*p[a]+cs*p[b]);}
    p
}
impl VolumeDrag {
    fn update(&mut self,pointer:egui::Pos2,dims:[f64;2]) {
        let mut next=self.base;
        let delta=pointer-self.start;
        match &mut self.handle{
            VolumeHandle::Move{axis,direction,ppu}=>{
                next.center[*axis]+=(delta.dot(*direction)/ *ppu) as f64*self.precision;
                let (lo,hi)=match *axis{0=>(-dims[0],2.*dims[0]),1=>(-dims[1],2.*dims[1]),_=>(-5000.,5000.)};
                next.center[*axis]=next.center[*axis].clamp(lo,hi);
            }
            VolumeHandle::Scale{axis,direction}=>{
                let factor=(delta.dot(*direction) as f64*self.precision/60.).clamp(-8.,8.).exp();
                let [x,y,z]=next.extent;
                let hmin=dims[1]*0.05;let hmax=dims[1]*4.;
                match *axis{
                    0=>next.extent[0]=(x*factor).clamp(0.25*y,3.*y),
                    2=>next.extent[2]=(z*factor).clamp(0.25*y,3.*y),
                    1=>{let lo=hmin.max(x/3.).max(z/3.);let hi=hmax.min(x/0.25).min(z/0.25);
                        if lo<=hi{next.extent[1]=(y*factor).clamp(lo,hi);}},
                    _=>{let factor=factor.clamp(hmin/y,hmax/y);next.extent=next.extent.map(|v|v*factor);}
                }
            }
            VolumeHandle::Rotate{axis,ring,previous,accumulated}=>{
                let angle=ring_angle_near(ring,pointer,Some(*previous));
                *accumulated+=(angle-*previous+std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)-std::f64::consts::PI;
                *previous=angle;let value=next.rotation[*axis]+accumulated.to_degrees()*self.precision;
                next.rotation[*axis]=if (-360. ..=360.).contains(&value){value}else{(value+180.).rem_euclid(360.)-180.};
            }
        }
        if next.center.iter().chain(&next.extent).chain(&next.rotation).all(|n|n.is_finite())&&next.extent.iter().all(|n|*n>0.){self.draft=next;}
    }
}
fn paint_volume_cage(painter:&egui::Painter,points:[Option<egui::Pos2>;8],color:Color32){
    for i in 0..8{if let Some(p)=points[i]{for axis in [1,2,4]{
        if i&axis==0{if let Some(q)=points[i|axis]{painter.line_segment([p,q],egui::Stroke::new(2.5,Color32::from_black_alpha(105)));
            painter.line_segment([p,q],egui::Stroke::new(1.,color));}}}
        painter.circle_filled(p,2.,color);
    }}
}
fn volume_domain_enabled(ui:&egui::Ui)->bool{
    ui.data_mut(|d|d.get_persisted::<bool>(egui::Id::new("volume-domain-visible"))).unwrap_or(true)
}
fn active_volume_effect<'a>(doc:&'a Document,owner:&VolumeOwner,time:Time)->Option<&'a aetherflow_headless::document::Effect>{
    if owner.composition!=doc.composition().id{return None;}
    let layer=doc.composition().layers.iter().find(|l|l.id==owner.layer&&evaluate::layer_enabled_in_scope(doc,l,time)&&evaluate::layer_active(l,time))?;
    layer.effects.first().filter(|e|e.enabled&&e.kind=="density3d")
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct DeformBinding{layer:String,asset:String,step:String}
#[derive(Clone)]
enum DeformHandle{Translate{axis:usize,direction:Vec2,ppu:f32},Rotate{axis:usize,ring:Vec<egui::Pos2>,previous:f64,accumulated:f64},Limit{lower:bool,direction:Vec2,ppu:f32}}
struct DeformDrag{
    binding:DeformBinding,view:u8,session:u64,revision:u64,frame:i64,time:Time,
    start:egui::Pos2,base:aetherflow_headless::deformation::Step,draft:aetherflow_headless::deformation::Step,
    handle:DeformHandle,precision:f64,
}
impl DeformDrag{
    fn update(&mut self,pointer:egui::Pos2){
        let mut next=self.base.clone();
        match &mut self.handle{
            DeformHandle::Translate{axis,direction,ppu}=>{next.position[*axis]=(next.position[*axis]+((pointer-self.start).dot(*direction)/ *ppu)as f64*self.precision).clamp(-100000.,100000.);}
            DeformHandle::Rotate{axis,ring,previous,accumulated}=>{
                let angle=ring_angle_near(ring,pointer,Some(*previous));let delta=(angle-*previous+std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)-std::f64::consts::PI;
                *accumulated+=delta;*previous=angle;next.rotation[*axis]=(next.rotation[*axis]+accumulated.to_degrees()*self.precision).clamp(-36000.,36000.);
            }
            DeformHandle::Limit{lower,direction,ppu}=>{
                let delta=((pointer-self.start).dot(*direction)/ *ppu)as f64*self.precision;
                if *lower{next.lower=(next.lower+delta).clamp(-100000.,next.upper-0.1);}else{next.upper=(next.upper+delta).clamp(next.lower+0.1,100000.);}
            }
        }
        self.draft=next;
    }
}
fn locator_object_point(point:[f64;3],object:&aetherflow_headless::document::ObjectTransform,source_scale:[f64;3])->[f64;3]{
    let p=std::array::from_fn(|i|(point[i]*source_scale[i]-object.anchor[i])*object.scale[i]);
    let r=aetherflow_headless::deformation::rotate(p,object.rotation,false);
    [object.position[0]+object.anchor[0]+r[0],object.position[1]-object.anchor[1]-r[1],object.position[2]+object.anchor[2]+r[2]]
}
fn locator_source_step<'a>(doc:&'a Document,binding:&DeformBinding)->Option<&'a aetherflow_headless::deformation::Step>{
    let item=doc.assets.iter().find(|a|a.id==binding.asset)?;
    let aetherflow_headless::geometry::Geometry::Deform(stack)=aetherflow_headless::geometry::recipe(item)? else{return None};
    stack.steps.iter().find(|s|s.id==binding.step)
}
fn write_locator_step(doc:&mut Document,binding:&DeformBinding,value:&aetherflow_headless::deformation::Step)->bool{
    let Some(item)=doc.assets.iter_mut().find(|a|a.id==binding.asset)else{return false};
    let Some(aetherflow_headless::geometry::Geometry::Deform(stack))=item.primitive.as_mut().and_then(|p|p.geometry.as_mut())else{return false};
    let Some(step)=stack.steps.iter_mut().find(|s|s.id==binding.step)else{return false};*step=value.clone();true
}
#[derive(Clone)]
struct InstanceArrayDraft{layer:String,composition:String,modifier:String,property:String,field:egui::Id,base:f64,value:f64,session:u64,revision:u64,frame:i64,time:Time}
struct InspectorObjectDraft{
    layer:Layer,
    field:egui::Id,
    value:aetherflow_headless::document::ObjectTransform,
    base:aetherflow_headless::document::ObjectTransform,
    session:u64,revision:u64,frame:i64,time:Time,
}
struct ReleaseBridge {
    session:u64,
    revision:u64,
    frame:i64,
    composition:String,
    editor:Option<aetherflow_headless::editor_camera::Navigation>,
    view:u8,
}
/// An ordinary local drag's successful commit. Unlike a stale pixel or
/// generic held-frame pick, this certifies exactly which existing authored
/// object and revision the artist was manipulating in the same Viewer.
struct KnownGizmoRelease{
    session:u64,revision:u64,frame:i64,time:Time,composition:String,layer:String,
}
fn eligible_known_release(doc:&Document,layer:&Layer,time:Time)->bool{
    layer.scene_3d&&layer.camera.is_none()&&layer.light.is_none()&&layer.object_transform.is_some()
        &&layer.modifiers.is_empty()&&layer.animation_nodes.is_empty()
        &&!layer.expressions.iter().any(|(p,e)|p.starts_with("object")&&e.enabled)
        &&evaluate::layer_enabled_in_scope(doc,layer,time)&&evaluate::layer_active(layer,time)
        &&!aetherflow_headless::rigging::owns(doc,&layer.id)&&!aetherflow_headless::rigging::references(doc,&layer.id)
        &&aetherflow_headless::parenting3d::link(doc,&layer.id).is_none()
        &&!doc.composition().layers.iter().any(|l|aetherflow_headless::parenting3d::link(doc,&l.id)
            .is_some_and(|link|link.parent.as_deref()==Some(layer.id.as_str())))
        &&aetherflow_headless::curve3d::get(doc,layer).is_none()
        &&layer.source.as_ref().is_some_and(|id|doc.assets.iter().any(|a|&a.id==id&&a.kind=="mesh"&&a.path.is_none())
            &&aetherflow_headless::live_geometry_output::asset_owner(doc,id).is_none())
}
struct Drag {
    layer: Layer,
    view: u8,
    plane: Option<(usize, Vec2)>,
    scaling: bool,
    ring: Vec<egui::Pos2>,
    angle: f64,
    accumulated: f64,
    precision: f64,
    axis: usize,
    rotate: bool,
    start: egui::Pos2,
    current: egui::Pos2,
    direction: Vec2,
    pixels_per_unit: f32,
    value: aetherflow_headless::document::ObjectTransform,
    session: u64,
    revision: u64,
    frame: i64,
    time: Time,
}

fn preview_key(
    session: u64,
    revision: u64,
    frame: i64,
    view: u8,
    transform: &aetherflow_headless::document::ObjectTransform,
) -> String {
    serde_json::to_string(&(session, revision, frame, view, transform)).unwrap_or_default()
}

fn render_drag_preview_gpu(
    doc: &Document,
    frame_index: i64,
    divisor: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
    let divisor = preview::divisor(divisor);
    let time = evaluate::frame_time(doc.composition(), frame_index).map_err(|e| e.to_string())?;
    let size = [
        doc.composition().width.div_ceil(divisor),
        doc.composition().height.div_ceil(divisor),
    ];
    // Use the actual preview render domain so adaptive ray budgets (and
    // ordinary authored Preview settings) apply to live draft transforms.
    let reduced=if aetherflow_headless::scene_render_settings::hardware_requested(doc).is_some(){
        render::at_time_gpu_hardware_preview_cancelable(doc,time,divisor,cancelled).map(|(frame,_)|frame)
    }else{render::at_time_gpu_preview_cancelable(doc,time,divisor,cancelled)}.map_err(|e|e.to_string())?;
    let reduced=aetherflow_headless::guide_layer::overlay(doc,time,divisor,&reduced,cancelled).map_err(|e|e.to_string())?;
    let tone=aetherflow_headless::color_finishing::display_tone(doc);
    let display=aetherflow_headless::gpu_display::prepare_viewer_sized_with_tone(&reduced,size[0],size[1],aetherflow_headless::color_finishing::proof(doc,&doc.composition().id),tone,cancelled);
    display.map(Arc::new).map_err(|e| e.to_string())
}

// The live draft gizmo previously bypassed the ordinary preview worker
// profiler. Real quarter renders during a transform could therefore be
// invisible in an artist's report. Use the same native evaluator and
// telemetry only while capture is active; normal production preview
// retains the established direct GPU path.
pub(super) fn render_drag_preview_profiled(
    doc:&Document,frame:i64,divisor:u32,revision:u64,
    capture:&profiler::Capture,context:PreviewRequestContext,started:Instant,
    cancelled:&dyn Fn()->bool,
)->Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,String>{
    let Some(ticket)=capture.ticket() else{return render_drag_preview_gpu(doc,frame,divisor,cancelled);};
    let queued_ms=started.elapsed().as_secs_f64()*1000.;
    let time=evaluate::frame_time(doc.composition(),frame).map_err(|e|e.to_string())?;
    let q=preview::divisor(divisor);
    let size=[doc.composition().width.div_ceil(q),doc.composition().height.div_ceil(q)];
    let host=aetherflow_headless::profile_capture::begin();
    let (display,mut report,_)=super::render_preview_worker_frame_with_guide(
        doc,time,q,size,None,ticket.gpu_timestamps(),true,cancelled)?;
    report.telemetry.preview_context=Some(context);
    capture.record(ticket,frame,revision,false,q,started.elapsed().as_secs_f64()*1000.,queued_ms,!cancelled(),report.telemetry,host.finish_report());
    Ok(display)
}

fn value(d: &Drag, pointer: egui::Pos2) -> aetherflow_headless::document::ObjectTransform {
    let mut value = d.value.clone();
    let amount = (pointer - d.start).dot(d.direction) as f64 / d.pixels_per_unit as f64;
    let amount = amount * d.precision;
    if d.scaling {
        let factor = (amount / 60.).clamp(-12., 12.).exp();
        for axis in 0..3 {
            if d.axis == 3 || d.axis == axis {
                value.scale[axis] = (value.scale[axis] * factor).clamp(0.000001, 1000.);
            }
        }
    } else if d.rotate {
        value.rotation[d.axis] += if d.ring.is_empty() {
            amount
        } else {
            d.accumulated.to_degrees() * d.precision
        };
    } else if let Some((other, v)) = d.plane {
        let u = d.direction * d.pixels_per_unit;
        let delta = pointer - d.start;
        let det = u.x * v.y - u.y * v.x;
        if det.abs() > 1e-8 {
            value.position[d.axis] += ((delta.x * v.y - delta.y * v.x) / det) as f64 * d.precision;
            value.position[other] += ((u.x * delta.y - u.y * delta.x) / det) as f64 * d.precision;
        }
    } else {
        value.position[d.axis] += amount;
    }
    value
}
// Native placement authoring properties are intentionally limited to the actual
// distribution evaluator; animated tracks retain their existing key editor.
fn instance_numeric_value(m:&aetherflow_headless::modifiers::Modifier,property:&str,t:Time)->Option<f64>{
    use aetherflow_headless::mograph::{self,Node,SurfaceMode};
    if !mograph::is_distribution(m){return None;}
    match property {
        "$copies" if !matches!(m.node,Some(Node::Surface{..}))||m.surface_placement.as_ref().is_none_or(|p|p.mode==SurfaceMode::Area)=>Some(m.copies as f64),
        "$rows"=>match m.node{Some(Node::Grid{rows})=>Some(rows as f64),_=>None},
        "$depth" if matches!(m.node,Some(Node::Grid{..}))=>Some(mograph::grid_depth(m) as f64),
        "$seed" if matches!(m.node,Some(Node::Surface{..}|Node::Radial{..}))||m.node.is_none()&&m.per_instance=>Some(m.seed as f64),
        _ if mograph::parameter(m,property)&&!m.tracks.iter().any(|t|t.property==property)=>m.value(property,t).ok(),
        _=>None,
    }
}
fn write_instance_numeric(m:&mut aetherflow_headless::modifiers::Modifier,property:&str,value:f64,t:Time)->bool{
    if !value.is_finite()||instance_numeric_value(m,property,t).is_none(){return false;}
    match property{
        "$copies" if value.fract()==0.&&(1.0..=64.).contains(&value)=>{
            if let Some(aetherflow_headless::mograph::Node::Grid{rows})=m.node{
                if !aetherflow_headless::mograph::matrix_count_valid(value as u32,rows,aetherflow_headless::mograph::grid_depth(m)){return false;}
            }m.copies=value as u32;
        }
        "$depth" if value.fract()==0.&&(1.0..=64.).contains(&value)=>{if !aetherflow_headless::mograph::set_grid_depth(m,value as u32){return false;}}
        "$rows" if value.fract()==0.&&(1.0..=64.).contains(&value)=>{
            if let Some(aetherflow_headless::mograph::Node::Grid{rows})=m.node{
                if !aetherflow_headless::mograph::matrix_count_valid(m.copies,value as u32,aetherflow_headless::mograph::grid_depth(m)){return false;}
                let _=rows;m.node=Some(aetherflow_headless::mograph::Node::Grid{rows:value as u32});
            }else{return false;}
        }
        "$seed" if value.fract()==0.&&(0.0..=u32::MAX as f64).contains(&value)=>m.seed=value as u32,
        "$copies"|"$rows"|"$depth"|"$seed"=>return false,
        _=>{
            let Some((_,_,_,min,max))=aetherflow_headless::modifiers::PARAMETERS.iter().find(|p|p.0==property)else{return false;};
            if !(*min..=*max).contains(&value){return false;}
            m.values.insert(property.into(),value);
        }
    }
    true
}
impl Studio {
    fn instance_array_scope_current(&self,d:&InstanceArrayDraft)->bool{
        d.session==self.session.session_id()&&d.revision==self.session.revision()&&d.frame==self.frame&&d.time==self.time()
            &&d.layer==self.selected&&d.composition==self.session.document().composition().id
            &&self.session.document().composition().layers.iter().find(|l|l.id==d.layer).is_some_and(|l|
                l.scene_3d&&aetherflow_headless::mograph3d::generator(l)&&l.modifiers.iter().any(|m|m.id==d.modifier&&instance_numeric_value(m,&d.property,d.time).is_some()))
    }
    pub(super) fn instance_array_draft_value(&self,layer:&str,modifier:&str,property:&str)->Option<f64>{
        self.authoring.comp_gizmo.instance_array.as_ref().filter(|d|d.layer==layer&&d.modifier==modifier&&d.property==property&&self.instance_array_scope_current(d)).map(|d|d.value)
    }
    pub(super) fn stage_instance_array_drag(&mut self,field:egui::Id,layer:&str,modifier:&str,property:&str,value:f64)->bool{
        if !value.is_finite(){return false;}
        if self.authoring.comp_gizmo.instance_array.is_none(){
            if self.gizmo_active()||!self.flush_fields(){return false;}
            // A normal Workflow Instance node owns its native controller even
            // if the Timeline still selects the source mesh. Synchronize only
            // that certified owner, without switching the Workflow/Inspector.
            if self.selected!=layer {
                let doc=self.session.document();
                let state=&self.authoring.nodes.workflows;
                let attached=self.active_mograph_owner()==Some(layer);
                let normal=!state.legacy&&state.attached_mograph.is_none()
                    &&aetherflow_headless::workflows::read(doc).is_ok_and(|b|b.workflows.iter().any(|w|w.id==state.active&&w.nodes.iter().any(|n|
                        state.selected.as_deref()==Some(n.id.as_str())&&n.object_mesh_instances&&n.object_layer.as_deref()==Some(layer)&&n.item.as_deref()==Some(doc.composition().id.as_str()))));
                if !(attached||normal){return false;}
                self.selected=layer.into();self.ux.selected.clear();self.ux.selected.insert(layer.into());self.alpha.tool=alpha::Tool::Select;
            }
            let doc=self.session.document();
            let Some(l)=doc.composition().layers.iter().find(|l|l.id==layer&&l.id==self.selected&&l.scene_3d&&aetherflow_headless::mograph3d::generator(l))else{return false};
            let Some(m)=l.modifiers.iter().find(|m|m.id==modifier&&instance_numeric_value(m,property,self.time()).is_some())else{return false};
            let t=self.time();let Some(base)=instance_numeric_value(m,property,t)else{return false};
            let draft=InstanceArrayDraft{layer:layer.into(),composition:doc.composition().id.clone(),modifier:modifier.into(),property:property.into(),field,base,value:base,session:self.session.session_id(),revision:self.session.revision(),frame:self.frame,time:t};
            let state=&mut self.authoring.comp_gizmo;state.serial=state.serial.wrapping_add(1);state.invalidate_preview();state.instance_array=Some(draft);
        }
        let Some(d)=self.authoring.comp_gizmo.instance_array.as_ref()else{return false};
        if d.field!=field||d.layer!=layer||d.modifier!=modifier||d.property!=property||!self.instance_array_scope_current(d){return false;}
        let Some(m)=self.session.document().composition().layers.iter().find(|l|l.id==d.layer).and_then(|l|l.modifiers.iter().find(|m|m.id==d.modifier))else{return false};
        let mut candidate=m.clone();
        // Reject invalid scalar/integer inputs before any draft render. The
        // existing full-document validation remains authoritative at release.
        if !write_instance_numeric(&mut candidate,property,value,d.time){return true;}
        self.authoring.comp_gizmo.instance_array.as_mut().unwrap().value=value;self.playing=false;true
    }
    pub(super) fn finish_instance_array_drag(&mut self,field:Option<egui::Id>){
        if field.is_some_and(|id|self.authoring.comp_gizmo.instance_array.as_ref().is_none_or(|d|d.field!=id)){return;}
        let Some(d)=self.authoring.comp_gizmo.instance_array.take()else{return};
        if !self.instance_array_scope_current(&d){self.authoring.comp_gizmo.invalidate_preview();return;}
        if d.value!=d.base{
            let mut next=self.session.snapshot().document;
            let Some(l)=next.composition_mut().layers.iter_mut().find(|l|l.id==d.layer)else{return};
            let Some(m)=l.modifiers.iter_mut().find(|m|m.id==d.modifier)else{return};
            if !write_instance_numeric(m,&d.property,d.value,d.time){self.authoring.comp_gizmo.invalidate_preview();return;}
            if aetherflow_headless::mograph::uses_matrix3d(m){editor::feature(&mut next,aetherflow_headless::mograph::MATRIX_3D_FEATURE);}
            self.apply(vec![Command::ReplaceDocument{document:next}]);
        }
        self.bridge_gizmo_commit(d.session,d.revision,d.frame,d.composition);
    }
    fn reconcile_instance_array_drag(&mut self,ctx:&egui::Context,finish:bool){
        let stale=self.authoring.comp_gizmo.instance_array.as_ref().is_some_and(|d|!self.instance_array_scope_current(d));
        if stale||ctx.input(|i|!i.focused||i.key_pressed(egui::Key::Escape)){
            if self.authoring.comp_gizmo.instance_array.take().is_some(){self.authoring.comp_gizmo.invalidate_preview();}
        }else if finish&&ctx.input(|i|i.pointer.primary_released()){self.finish_instance_array_drag(None);}
    }
    fn inspector_object_scope_current(&self,d:&InspectorObjectDraft)->bool{
        d.session==self.session.session_id()&&d.revision==self.session.revision()
            && d.frame==self.frame && d.layer.id==self.selected
    }
    pub(super) fn inspector_object_value(&self,layer:&Layer)->Option<aetherflow_headless::document::ObjectTransform>{
        self.authoring.comp_gizmo.inspector.as_ref()
            .filter(|d|d.layer.id==layer.id&&self.inspector_object_scope_current(d))
            .map(|d|d.value.clone())
    }
    pub(super) fn inspector_object_drag_field(&self,field:egui::Id)->bool{
        self.authoring.comp_gizmo.inspector.as_ref().is_some_and(|d|d.field==field&&self.inspector_object_scope_current(d))
    }
    pub(super) fn stage_inspector_object_drag(&mut self,field:egui::Id,label:&str,values:[f64;3])->bool{
        if self.authoring.comp_gizmo.inspector.is_none(){
            if self.authoring.comp_gizmo.drag.is_some() || self.authoring.comp_gizmo.field_drag.is_some() || !self.flush_fields(){return false;}
            let Some(layer)=self.layer().filter(|l|l.scene_3d&&l.camera.is_none()) else{return false;};
            let time=self.time();
            let Ok(Some(base))=evaluate::object_transform(&layer,time) else{return false;};
            let snapshot=self.session.snapshot();
            let state=&mut self.authoring.comp_gizmo;
            state.serial=state.serial.wrapping_add(1);
            state.invalidate_preview();
            state.inspector=Some(InspectorObjectDraft{
                layer,field,value:base.clone(),base,session:snapshot.session_id,
                revision:snapshot.revision,frame:self.frame,time,
            });
        }
        if !self.inspector_object_drag_field(field){return false;}
        let draft=self.authoring.comp_gizmo.inspector.as_mut().unwrap();
        match label{
            "Position"=>draft.value.position=values,
            "Rotation"=>draft.value.rotation=values,
            "Scale"=>draft.value.scale=values.map(|v|v/100.),
            _=>return false,
        }
        self.playing=false;
        true
    }
    pub(super) fn finish_inspector_object_drag(&mut self,field:Option<egui::Id>){
        let state=&mut self.authoring.comp_gizmo;
        if field.is_some_and(|id|state.inspector.as_ref().is_none_or(|d|d.field!=id)){return;}
        let Some(d)=state.inspector.take() else{return;};
        if !self.inspector_object_scope_current(&d){
            self.authoring.comp_gizmo.invalidate_preview();return;
        }
        let mut commands=Vec::new();
        for (properties,value,base) in [
            (&aetherflow_headless::document::OBJECT_PROPERTIES[0..3],d.value.position,d.base.position),
            (&aetherflow_headless::document::OBJECT_PROPERTIES[3..6],d.value.rotation,d.base.rotation),
            (&aetherflow_headless::document::OBJECT_PROPERTIES[6..9],d.value.scale,d.base.scale),
        ]{
            for axis in 0..3{
                if value[axis]!=base[axis]{
                    commands.push(editor::property(&d.layer,properties[axis],serde_json::json!(value[axis]),d.time,false));
                }
            }
        }
        if !commands.is_empty(){self.apply(commands);}
        let composition=self.session.document().composition().id.clone();
        self.bridge_gizmo_commit(d.session,d.revision,d.frame,composition);
    }
    pub(super) fn reconcile_inspector_object_drag(&mut self,ctx:&egui::Context,finish:bool){
        self.reconcile_instance_array_drag(ctx,finish);
        let stale=self.authoring.comp_gizmo.inspector.as_ref().is_some_and(|d|!self.inspector_object_scope_current(d));
        if stale || ctx.input(|i|!i.focused||i.key_pressed(egui::Key::Escape)){
            if self.authoring.comp_gizmo.inspector.take().is_some(){self.authoring.comp_gizmo.invalidate_preview();}
        }else if finish&&ctx.input(|i|i.pointer.primary_released()){
            self.finish_inspector_object_drag(None);
        }
    }
    fn selected_spherical_field(&self,doc:&Document)->Option<(FieldBinding,Layer,bool)>{
        self.selected_field_at(doc,self.time())
    }
    fn selected_field_at(&self,doc:&Document,time:Time)->Option<(FieldBinding,Layer,bool)>{
        let (owner,field)=if let Some(owner)=self.active_mograph_owner(){
            (owner,self.authoring.nodes.workflows.mograph_graph.scoped_selected_modifier(self.session.session_id(),&doc.composition().id,owner)?)
        }else{self.normal_workflow_field()?};
        if self.selected!=owner{return None;}
        let l=doc.composition().layers.iter().find(|l|l.id==owner)?;
        let m=l.modifiers.iter().find(|m|m.id==field)?;
        if !matches!(m.node,Some(aetherflow_headless::mograph::Node::Field(_))){return None;}
        let active=m.enabled&&evaluate::layer_enabled_in_scope(doc,l,time)&&l.modifiers.iter().any(|consumer|aetherflow_headless::mograph::field_affects(l,consumer,field)&&aetherflow_headless::mograph::stage_executes(l,&consumer.id));
        Some((FieldBinding{owner:owner.into(),field:field.into()},l.clone(),active))
    }
    fn field_drag_scope_current(&self,d:&FieldDrag)->bool{
        d.session==self.session.session_id()&&d.revision==self.session.revision()&&d.frame==self.frame&&d.time==self.time()&&
        self.selected_spherical_field(self.session.document()).is_some_and(|(b,_,active)|active&&b==d.binding)
    }
    /// True viewport-only native influence guide. 3D field coordinates use
    /// exact evaluator group/source affine; 2D fields already live in comp
    /// world space. No new layer/shape or renderable sphere is ever authored.
    #[allow(clippy::too_many_arguments)]
    fn spherical_field_view(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,doc:&Document,origin:egui::Pos2,scale:f32,clip:Rect,view:u8,project:&dyn Fn([f64;3])->Option<egui::Pos2>,time:Time,interactive:bool)->Option<bool>{
        let(binding,layer,active)=self.selected_field_at(doc,time)?;
        // Paint-only on held images and on disconnected/disabled fields.
        // Never advertise active influence or hit-test an inactive field.
        if self.dialog_open(){return Some(false);}
        let interactive=interactive&&active;
        if !active{
            if self.authoring.comp_gizmo.field_drag.take().is_some(){self.authoring.comp_gizmo.invalidate_preview();}
        }
        if !layer.scene_3d&&view>1{return Some(false);}
        let field=layer.modifiers.iter().find(|m|m.id==binding.field)?;
        use aetherflow_headless::mograph::{Field,Node};
        let Some(Node::Field(kind))=field.node else{return Some(false)};
        let spherical=kind==Field::Spherical;
        let Some(base)=FieldValues::read(field,time)else{return Some(false);};
        let space=if layer.scene_3d{
            let Ok(space)=aetherflow_headless::mograph3d::field_space(doc,&layer.id,time)else{return Some(false);};space
        }else{aetherflow_headless::parenting3d::IDENTITY};
        let screen=|p:[f64;3]|if layer.scene_3d{project(aetherflow_headless::parenting3d::point(space,p))}
            else{Some(origin+egui::vec2(p[0]as f32,p[1]as f32)*scale)};
        if let Some(d)=self.authoring.comp_gizmo.field_drag.as_mut().filter(|d|interactive&&d.view==view){
            if let Some(p)=ctx.input(|i|i.pointer.interact_pos()){d.update(p);}
        }
        let shown=self.authoring.comp_gizmo.field_drag.as_ref().filter(|d|interactive&&d.view==view).map_or(base,|d|d.draft);
        let Some(center)=screen(shown.center)else{
            // A field moved behind a perspective camera cannot keep a
            // captured unprojectable handle or fall into the owner gizmo.
            if interactive&&self.authoring.comp_gizmo.field_drag.as_ref().is_some_and(|d|d.view==view){
                self.authoring.comp_gizmo.field_drag=None;self.authoring.comp_gizmo.invalidate_preview();
            }
            return Some(false);
        };
        let painter=ui.painter().with_clip_rect(clip);
        let color=if active{Color32::from_rgb(237,176,94)}else{Color32::from_rgb(154,139,118)};
        let planes=if layer.scene_3d{3}else{1};
        // A 2D controller samples p.z=0. Legacy documents may contain a
        // nonzero spherical z; show the actual section through that plane.
        let plane_radius=|extent:f64|if layer.scene_3d{extent}else{(extent*extent-shown.center[2]*shown.center[2]).max(0.).sqrt()};
        if spherical {for plane in 0..planes{
            let(a,b)=match plane{0=>(0,1),1=>(0,2),_=>(1,2)};
            for (fraction,stroke) in [(1.,egui::Stroke::new(1.7,color)),(0.5,egui::Stroke::new(1.,color.gamma_multiply(0.43)))]{
                let radius=plane_radius(shown.extent*fraction);if radius<=0.{continue;}
                let mut prev=None;
                for i in 0..=96{let angle=i as f64*std::f64::consts::TAU/96.;let mut p=shown.center;
                    p[a]+=radius*angle.cos();p[b]+=radius*angle.sin();
                    let q=screen(p);if let(Some(old),Some(new))=(prev,q){if fraction==1.||i/4%2==0{painter.line_segment([old,new],stroke);}}prev=q;}
            }
        }}
        let (sn,cs)=shown.rotation.to_radians().sin_cos();
        let local=|x:f64,y:f64|[shown.center[0]+x*cs-y*sn,shown.center[1]+x*sn+y*cs,shown.center[2]];
        if kind==Field::Linear{
            // Real evaluator: parallel planes w=0 and w=1, unbounded in
            // perpendicular directions. The finite viewport lines are guides.
            for x in [0.,shown.extent]{if let (Some(a),Some(b))=(screen(local(x,-shown.extent*0.65)),screen(local(x,shown.extent*0.65))){painter.line_segment([a,b],(1.7,color));}}
            if let Some(end)=screen(local(shown.extent,0.)){painter.arrow(center,end-center,(1.4,color));}
        }else if kind==Field::Noise{
            // One actual lattice cell, not a finite influence boundary.
            let corners=[[0.,0.],[shown.extent,0.],[shown.extent,shown.extent],[0.,shown.extent],[0.,0.]];
            for pair in corners.windows(2){if let (Some(a),Some(b))=(screen(local(pair[0][0],pair[0][1])),screen(local(pair[1][0],pair[1][1]))){painter.line_segment([a,b],(1.5,color));}}
        }
        painter.circle_filled(center,4.,color);painter.line_segment([center-egui::vec2(8.,0.),center+egui::vec2(8.,0.)],(1.4,color));
        painter.line_segment([center-egui::vec2(0.,8.),center+egui::vec2(0.,8.)],(1.4,color));
        painter.text(center+egui::vec2(10.,-14.),egui::Align2::LEFT_CENTER,format!("{}{}",match kind{Field::Spherical=>"Spherical Field",Field::Linear=>"Linear Field · unbounded strip",Field::Noise=>"Noise Field · repeating lattice"},if !active{" · inactive"}else if !interactive{" · preview pending"}else{""}),egui::FontId::proportional(12.),color);
        #[cfg(test)] ctx.data_mut(|d|d.insert_temp(egui::Id::new(("native-field-center-test",view)),center));
        let mut axes=[Vec2::ZERO;3];let dims=if layer.scene_3d&&spherical{3}else{2};
        for i in 0..dims{let mut p=shown.center;p[i]+=1.;if let Some(q)=screen(p){axes[i]=q-center;}}
        // Choose the actual most clearly projected radius endpoint, not a
        // screen-space radius approximation. Its derivative is in local px.
        let fixed_radius=self.authoring.comp_gizmo.field_drag.as_ref().filter(|d|interactive&&d.view==view).and_then(|d|match d.handle{FieldHandle::Radius{axis,sign,..}=>Some((axis,sign)),_=>None});
        let mut radius=None;
        if spherical {for axis in 0..dims{for sign in [1.,-1.]{
            if fixed_radius.is_some_and(|(a,b)|a!=axis||b!=sign){continue;}
            let radial=plane_radius(shown.extent);if radial<=0.{continue;}
            let mut p=shown.center;p[axis]+=radial*sign;
            if let Some(q)=screen(p){let mut p2=p;p2[axis]+=(plane_radius(shown.extent+1.)-radial)*sign;
                if let Some(q2)=screen(p2){let derivative=q2-q;let distance=q.distance(center);
                    if clip.contains(q)&&distance>13.&&derivative.length_sq()>1e-8&&radius.as_ref().is_none_or(|(best,_,_,_,_) : &(f32,egui::Pos2,Vec2,usize,f64)|distance>*best){
                        radius=Some((distance,q,derivative,axis,sign));
                    }
                }
            }
        }}}else if let (Some(q),Some(q2))=(screen(local(shown.extent,0.)),screen(local(shown.extent+1.,0.))){
            let derivative=q2-q;if clip.contains(q)&&derivative.length_sq()>1e-8&&q.distance(center)>13.{radius=Some((q.distance(center),q,derivative,0,1.));}
        }
        let p=ctx.pointer_hover_pos().filter(|p|interactive&&clip.contains(*p));
        let mut hit=None;
        if clip.contains(center)&&p.is_some_and(|p|p.distance(center)<=10.){hit=Some(FieldHandle::Center{axes,depth:layer.scene_3d&&spherical&&ctx.input(|i|i.modifiers.shift)});}
        if let Some((_,q,derivative,axis,sign))=radius{
            painter.rect_filled(Rect::from_center_size(q,Vec2::splat(8.)),1.,color);
            painter.text(q+egui::vec2(7.,0.),egui::Align2::LEFT_CENTER,format!("{} {:.1}",if spherical{"R"}else{"Extent"},shown.extent),egui::FontId::proportional(11.),color);
            if hit.is_none()&&p.is_some_and(|p|p.distance(q)<=9.){hit=Some(FieldHandle::Radius{derivative,axis,sign});}
        }
        if kind==Field::Linear{
            let r=shown.extent*0.65;
            if let (Some(q),Some(q2))=(screen(local(0.,r)),screen([shown.center[0]-r*(shown.rotation+1.).to_radians().sin(),shown.center[1]+r*(shown.rotation+1.).to_radians().cos(),shown.center[2]])){
                let derivative=q2-q;
                if clip.contains(q)&&q.distance(center)>13.&&derivative.length_sq()>1e-8{
                    painter.circle_stroke(q,5.,(1.6,color));
                    painter.text(q+egui::vec2(7.,0.),egui::Align2::LEFT_CENTER,format!("Angle {:.1}°",shown.rotation),egui::FontId::proportional(11.),color);
                    if hit.is_none()&&p.is_some_and(|p|p.distance(q)<=9.){hit=Some(FieldHandle::Rotation{derivative});}
                }
            }
        }
        if !interactive{return Some(false);}
        let mut busy=hit.is_some()||self.authoring.comp_gizmo.field_drag.is_some();
        if hit.is_some(){ctx.set_cursor_icon(egui::CursorIcon::Grab);}
        if self.authoring.comp_gizmo.field_drag.is_none()&&ctx.input(|i|i.pointer.primary_pressed()){
            if let (Some(pointer),Some(handle))=(p,hit){
                self.authoring.comp_gizmo.serial=self.authoring.comp_gizmo.serial.wrapping_add(1);
                self.authoring.comp_gizmo.invalidate_preview();
                self.authoring.comp_gizmo.field_drag=Some(FieldDrag{binding:binding.clone(),session:self.session.session_id(),revision:self.session.revision(),frame:self.frame,time,view,start:pointer,base,draft:base,handle});
                self.playing=false;busy=true;
            }
        }
        let dragging=self.authoring.comp_gizmo.field_drag.is_some();
        if let Some(d)=self.authoring.comp_gizmo.field_drag.as_ref().filter(|d|d.view==view){
            let mut draft=layer.clone();
            if apply_field_values(&mut draft,&d.binding,d.base,d.draft,d.time){
                let object=evaluate::object_transform(&layer,time).ok().flatten().unwrap_or_default();
                self.drive_object_draft_preview(ctx,doc,&draft,&object,view,dragging);
            }
        }
        if self.authoring.comp_gizmo.field_drag.as_ref().is_some_and(|d|d.view==view)&&ctx.input(|i|i.pointer.primary_released()){
            if let Some(d)=self.authoring.comp_gizmo.field_drag.take(){
                if self.field_drag_scope_current(&d)&&d.draft!=d.base{
                    let mut next=self.session.snapshot().document;
                    if let Some(l)=next.composition_mut().layers.iter_mut().find(|l|l.id==d.binding.owner){
                        if apply_field_values(l,&d.binding,d.base,d.draft,d.time){
                            match next.validate(){Ok(())=>self.apply(vec![Command::ReplaceDocument{document:next}]),Err(e)=>self.status=e.to_string()}
                        }
                    }
                }
                self.bridge_gizmo_commit(d.session,d.revision,d.frame,doc.composition().id.clone());
            }
        }
        if dragging{ctx.request_repaint();}
        Some(busy)
    }

    fn bridge_gizmo_commit(&mut self,session:u64,revision:u64,frame:i64,composition:String){
        let editor=self.editor_view();
        let state=&mut self.authoring.comp_gizmo;
        state.preview_generation.fetch_add(1,AtomicOrdering::AcqRel);
        state.pending_key=None;
        state.attempted_key.clear();
        if self.session.session_id()==session && self.session.revision()==revision+1
            && !state.preview_key.is_empty(){
            if let Some(view)=state.preview_view{
                state.release_bridge=Some(ReleaseBridge{
                    session,revision:self.session.revision(),frame,composition,editor,view,
                });
            }
        } else {state.invalidate_preview();}
    }
    /// A drag's last completed image can temporarily bridge its own commit,
    /// but never replaces the real native preview or acquires its exact cache
    /// identity. Other revisions, frames, compositions or views cannot use it.
    pub(super) fn gizmo_display_texture(&mut self,doc:&Document,view:u8)->Option<egui::TextureId>{
        if let Some(drag)=self.authoring.comp_gizmo.drag.as_ref(){
            let state=&self.authoring.comp_gizmo;
            return (drag.session==self.session.session_id() && drag.revision==self.session.revision()
                && drag.frame==self.frame && drag.layer.id==self.selected
                && state.preview_view==Some(view)&&!state.preview_key.is_empty())
                .then(||state.preview.as_ref().map(|p|p.id)).flatten();
        }
        if let Some(d)=self.authoring.comp_gizmo.deform_drag.as_ref(){
            let state=&self.authoring.comp_gizmo;
            return (d.session==self.session.session_id()&&d.revision==self.session.revision()&&d.frame==self.frame&&d.binding.layer==self.selected
                &&state.preview_view==Some(view)&&!state.preview_key.is_empty()).then(||state.preview.as_ref().map(|p|p.id)).flatten();
        }
        if let Some(d)=self.authoring.comp_gizmo.field_drag.as_ref(){
            let state=&self.authoring.comp_gizmo;
            return (self.field_drag_scope_current(d)&&state.preview_view==Some(view)&&!state.preview_key.is_empty())
                .then(||state.preview.as_ref().map(|p|p.id)).flatten();
        }
        if let Some(d)=self.authoring.comp_gizmo.inspector.as_ref(){
            let state=&self.authoring.comp_gizmo;
            return (self.inspector_object_scope_current(d)&&state.preview_view==Some(view)&&!state.preview_key.is_empty())
                .then(||state.preview.as_ref().map(|p|p.id)).flatten();
        }
        if let Some(d)=self.authoring.comp_gizmo.instance_array.as_ref(){
            let state=&self.authoring.comp_gizmo;
            return (self.instance_array_scope_current(d)&&state.preview_view==Some(view)&&!state.preview_key.is_empty())
                .then(||state.preview.as_ref().map(|p|p.id)).flatten();
        }
        let key=(self.session.session_id(),self.session.revision(),self.frame);
        let editor=self.editor_view();
        let state=&mut self.authoring.comp_gizmo;
        let bridge=state.release_bridge.as_ref()?;
        let matches=(bridge.session,bridge.revision,bridge.frame)==key
            && bridge.composition==doc.composition().id && bridge.editor==editor && bridge.view==view;
        if !matches || (self.shown==Some(key)&&self.shown_editor==editor) {
            state.release_bridge=None;
            state.preview_key.clear();
            state.preview_view=None;
            return None;
        }
        state.preview.as_ref().map(|p|p.id)
    }
    pub(super) fn gizmo_dragging_layer(&self,id:&str)->bool{
        self.authoring.comp_gizmo.drag.as_ref().is_some_and(|d|d.layer.id==id)
            || self.authoring.comp_gizmo.inspector.as_ref().is_some_and(|d|d.layer.id==id)
            || self.authoring.comp_gizmo.instance_array.as_ref().is_some_and(|d|d.layer==id)
            || self.authoring.comp_gizmo.deform_drag.as_ref().is_some_and(|d|d.binding.layer==id)
            || self.authoring.comp_gizmo.field_drag.as_ref().is_some_and(|d|d.binding.owner==id)
    }
    fn present_comp_gizmo_gpu_preview(
        &mut self,
        output: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) -> Result<egui::TextureId, String> {
        let state = self.gpu_render_state.as_ref().ok_or_else(|| {
            "GPU drag preview unavailable: eframe has no wgpu render state".to_owned()
        })?;
        let existing = self
            .authoring
            .comp_gizmo
            .preview
            .as_ref()
            .map(|preview| preview.id);
        let mut renderer = state.renderer.write();
        let id = if let Some(id) = existing {
            renderer.update_egui_texture_from_wgpu_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
                id,
            );
            id
        } else {
            renderer.register_native_texture(
                &state.device,
                output.view(),
                eframe::wgpu::FilterMode::Linear,
            )
        };
        drop(renderer);
        self.authoring.comp_gizmo.preview = Some(NativePreviewTexture { id, output });
        Ok(id)
    }

    fn volume_drag_scope_current(&self,d:&VolumeDrag)->bool{
        d.session==self.session.session_id()&&d.revision==self.session.revision()&&d.frame==self.frame&&d.time==self.time()
            &&self.selected==d.owner.layer&&self.session.document().composition().id==d.owner.composition
            &&self.live_volume_owner(&d.owner.layer).as_ref()==Some(&d.owner)
    }
    pub(super) fn reconcile_volume_drag(&mut self,ctx:&egui::Context){
        if self.authoring.comp_gizmo.volume_drag.as_ref().is_some_and(|d|!self.volume_drag_scope_current(d)
            ||self.alpha.item_view||self.smart_viewer_is_node()||self.dialog_open()
            ||self.ux.maximized_panel.as_ref().is_some_and(|n|n!="Composition")
            ||ctx.input(|i|!i.focused||i.key_pressed(egui::Key::Escape)||i.modifiers.alt||i.key_down(egui::Key::Space)))
        {self.authoring.comp_gizmo.volume_drag=None;self.authoring.comp_gizmo.invalidate_preview();}
    }
    pub(super) fn commit_volume_world(&mut self,owner:&VolumeOwner,time:Time,revision:u64,next:VolumeWorld){
        if self.session.revision()!=revision||self.selected!=owner.layer||self.time()!=time{return;}
        match aetherflow_headless::volume_graph::set_world_transform(self.session.document(),owner,time,next){
            Ok(doc) if &doc!=self.session.document()=>{
                match self.session.apply_grouped_editor(revision,&[Command::ReplaceDocument{document:doc}],
                    if self.history_user_phase{self.history_gesture}else{None},false){
                    Ok(_)=>{self.playing=false;self.fields_for=None;self.edit_started=Some(Instant::now());self.status="Volume world transform applied · Cmd+Z to undo".into();}
                    Err(e)=>self.status=e.to_string(),
                }
            }
            Ok(_)=>{}
            Err(e)=>self.status=e,
        }
    }
    pub(super) fn pick_live_volume_domain(&self,ui:&egui::Ui,doc:&Document,point:egui::Pos2,include_unselected:bool,project:&dyn Fn([f64;3])->Option<egui::Pos2>)->Option<String>{
        if !self.viewport_3d_controls{return None;}
        if !volume_domain_enabled(ui){return None;}
        let mut best:Option<(f32,String)>=None;
        for owner in aetherflow_headless::volume_graph::owners_in_composition(doc,&doc.composition().id){
            if !include_unselected&&owner.layer!=self.selected{continue;}
            let Some(e)=active_volume_effect(doc,&owner,self.time())else{continue;};
            let points=aetherflow_headless::volume::domain_corners(doc,&aetherflow_headless::effects::animated(e,self.time())).map(project);
            for i in 0..8{for axis in [1,2,4]{if i&axis!=0{continue;}if let(Some(a),Some(b))=(points[i],points[i|axis]){
                let distance=segment_distance(point,a,b);
                if distance<6.&&best.as_ref().is_none_or(|(d,_)|distance<*d){best=Some((distance,owner.layer.clone()));}
            }}}
        }
        best.map(|(_,layer)|layer)
    }
    pub(super) fn paint_unselected_live_volume_domains(&self,ui:&egui::Ui,doc:&Document,clip:Rect,project:&dyn Fn([f64;3])->Option<egui::Pos2>){
        if !self.viewport_3d_controls{return;}
        if !volume_domain_enabled(ui){return;}
        let painter=ui.painter().with_clip_rect(clip);
        for owner in aetherflow_headless::volume_graph::owners_in_composition(doc,&doc.composition().id){
            if owner.layer==self.selected{continue;}
            let Some(e)=active_volume_effect(doc,&owner,self.time())else{continue;};
            let points=aetherflow_headless::volume::domain_corners(doc,&aetherflow_headless::effects::animated(e,self.time())).map(project);
            #[cfg(test)]if let(Some(a),Some(b))=(points[0],points[1]){ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("volume-world-unselected-edge",&owner.layer)),a.lerp(b,0.5)));}
            paint_volume_cage(&painter,points,Color32::from_rgb(57,116,137));
        }
    }
    fn volume_world_view(&mut self,ui:&egui::Ui,ctx:&egui::Context,doc:&Document,clip:Rect,view:u8,
        project:&dyn Fn([f64;3])->Option<egui::Pos2>,time:Time,interactive:bool)->Option<bool>{
        let owner=aetherflow_headless::volume_graph::owner_for_layer(doc,&doc.composition().id,&self.selected)?;
        if self.selected_ids().len()>1{return Some(false);}
        let Some(effect)=active_volume_effect(doc,&owner,time)else{return Some(false);};
        if !volume_domain_enabled(ui){self.authoring.comp_gizmo.volume_drag=None;return Some(false);}
        let sampled=aetherflow_headless::effects::animated(effect,time);
        let world=VolumeWorld::from_effect(doc,&sampled);
        let dims=[doc.composition().width as f64,doc.composition().height as f64];
        if interactive{
            self.reconcile_volume_drag(ctx);
            if let Some(d)=self.authoring.comp_gizmo.volume_drag.as_mut().filter(|d|d.view==view){
                if let Some(pointer)=ctx.input(|i|i.pointer.interact_pos()){d.update(pointer,dims);}
            }
        }
        let draft=self.authoring.comp_gizmo.volume_drag.as_ref().filter(|d|d.owner==owner).map(|d|d.draft);
        let shown=draft.unwrap_or(world);
        let Some(center)=project(shown.center)else{return Some(self.authoring.comp_gizmo.volume_drag.is_some());};
        let painter=ui.painter().with_clip_rect(clip);
        if draft.is_some(){paint_volume_cage(&painter,shown.corners(doc,&sampled).map(project),Color32::from_rgb(90,213,238));}
        let combined=self.authoring.comp_gizmo.combined;
        let active_kind=if self.authoring.comp_gizmo.scale{2}else if self.authoring.comp_gizmo.rotate{1}else{0};
        let pointer=if interactive&&!self.dialog_open(){ctx.pointer_hover_pos().filter(|p|clip.contains(*p))}else{None};
        let mut busy=self.authoring.comp_gizmo.volume_drag.is_some();
        let mut handle:Option<VolumeHandle>=None;
        // If two projected controls overlap, prefer the nearest precise
        // handle instead of an arbitrary axis or a degenerate rotation ring.
        let mut best=6.5_f32;
        let colors=[Color32::from_rgb(235,62,62),Color32::from_rgb(66,205,105),Color32::from_rgb(76,145,255)];
        for axis in 0..3{
            for kind in 0..3{
                if !combined&&kind!=active_kind{continue;}
                let color=colors[axis];let mut unit=[0.;3];unit[axis]=1.;
                if kind==1{
                    let mut u=[0.;3];u[(axis+1)%3]=1.;let mut v=[0.;3];v[(axis+2)%3]=1.;
                    u=volume_rotate(u,shown.rotation,axis+1);v=volume_rotate(v,shown.rotation,axis+1);
                    let probe=|q:[f64;3]|project(std::array::from_fn(|i|shown.center[i]+q[i]*16.)).map(|p|(p-center)/16.);
                    let(Some(a),Some(b))=(probe(u),probe(v))else{continue;};
                    let unit=a.length().max(b.length());
                    if unit<0.00001||(a.x*b.y-a.y*b.x).abs()/(unit*unit)<0.08{continue;}
                    let radius=52./unit as f64;
                    let ring:Vec<_>=(0..128).filter_map(|i|{
                        let(sn,cs)=(i as f64*std::f64::consts::TAU/128.).sin_cos();
                        project(std::array::from_fn(|j|shown.center[j]+radius*(u[j]*cs+v[j]*sn)))
                    }).collect();
                    if ring.len()!=128{continue;}
                    let mut path=ring.clone();path.push(ring[0]);
                    let distance=pointer.map_or(f32::INFINITY,|p|path.windows(2).map(|pair|segment_distance(p,pair[0],pair[1])).fold(f32::INFINITY,f32::min));
                    painter.add(egui::Shape::line(path,egui::Stroke::new(if distance<6.5{3.}else{2.},color)));
                    #[cfg(test)]ctx.data_mut(|d|d.insert_temp(egui::Id::new(("volume-world-handle",view,kind as usize,axis)),(ring[16],ring[32])));
                    if distance<best{best=distance;handle=Some(VolumeHandle::Rotate{axis,previous:ring_angle(&ring,pointer.unwrap()),ring,accumulated:0.});}
                }else{
                    if kind==2{unit=volume_rotate(unit,shown.rotation,0);}
                    let Some(delta)=project(std::array::from_fn(|i|shown.center[i]+unit[i]*16.)).map(|p|(p-center)/16.)else{continue;};
                    let ppu=delta.length();if ppu<0.01{continue;}let direction=delta/ppu;
                    let end=center+direction*if combined{if kind==2{38.}else{78.}}else{64.};
                    let start=center+direction*if combined&&kind==0{60.}else{14.};
                    let distance=pointer.map_or(f32::INFINITY,|p|segment_distance(p,start,end));
                    if kind==2{painter.line_segment([center+direction*10.,end-direction*7.],egui::Stroke::new(if distance<6.5{3.}else{2.},color));
                        painter.rect_filled(Rect::from_center_size(end,Vec2::splat(10.)),1.,color);}
                    else{draw_axis_arrow(&painter,center,direction,end,color,if distance<6.5{3.}else{2.});}
                    #[cfg(test)]ctx.data_mut(|d|d.insert_temp(egui::Id::new(("volume-world-handle",view,kind as usize,axis)),(end,end+direction*26.)));
                    if distance<best{best=distance;handle=Some(if kind==2{VolumeHandle::Scale{axis,direction}}else{VolumeHandle::Move{axis,direction,ppu}});}
                }
            }
        }
        if combined||active_kind==2{
            painter.rect_stroke(Rect::from_center_size(center,Vec2::splat(13.)),1.,egui::Stroke::new(2.,Color32::WHITE),egui::StrokeKind::Inside);
            if pointer.is_some_and(|p|p.distance(center)<8.){handle=Some(VolumeHandle::Scale{axis:3,direction:egui::vec2(0.707,-0.707)});}
        }
        if let Some(handle)=handle{
            busy=true;ctx.set_cursor_icon(egui::CursorIcon::Grab);
            if interactive&&!self.authoring.comp_gizmo.is_dragging()&&ctx.input(|i|i.pointer.primary_pressed()){
                // Exact active graph ownership is validated once before capture,
                // not repeatedly parsing the graph at pointer/repaint speed.
                match aetherflow_headless::volume_graph::world_transform(self.session.document(),&owner,time){
                    Ok(base)=>{self.authoring.comp_gizmo.invalidate_preview();self.playing=false;
                        self.authoring.comp_gizmo.volume_drag=Some(VolumeDrag{owner:owner.clone(),session:self.session.session_id(),revision:self.session.revision(),
                            frame:self.frame,time,view,start:pointer.unwrap(),base,draft:base,handle,precision:if ctx.input(|i|i.modifiers.shift){0.1}else{1.}});}
                    Err(e)=>self.status=e,
                }
            }
        }
        if interactive&&self.authoring.comp_gizmo.volume_drag.as_ref().is_some_and(|d|d.view==view)&&ctx.input(|i|i.pointer.primary_released()){
            if let Some(d)=self.authoring.comp_gizmo.volume_drag.take(){
                if self.volume_drag_scope_current(&d){self.commit_volume_world(&d.owner,d.time,d.revision,d.draft);}
                self.authoring.comp_gizmo.invalidate_preview();
            }
            busy=true;
        }
        if self.authoring.comp_gizmo.volume_drag.is_some(){ctx.request_repaint();}
        Some(busy)
    }

    pub(super) fn paint_volume_domain(&self,ui:&egui::Ui,doc:&Document,clip:Rect,project:impl Fn([f64;3])->Option<egui::Pos2>){
        if !self.viewport_3d_controls{return;}
        if !volume_domain_enabled(ui){return}
        if self.authoring.comp_gizmo.volume_drag.as_ref().is_some_and(|d|d.owner.layer==self.selected&&self.volume_drag_scope_current(d)){return;}
        let time=self.time();
        let painter=ui.painter().with_clip_rect(clip);
        let Some(layer)=doc.composition().layers.iter().find(|l|l.id==self.selected && evaluate::layer_enabled_in_scope(doc,l,time) && evaluate::layer_active(l,time)) else{return};
        for (index,effect) in layer.effects.iter().enumerate(){
            if !effect.enabled || !matches!(effect.kind.as_str(),"density3d"|"density_instance") || (!self.authoring.effect_selection.is_empty() && !self.authoring.effect_selection.contains(&index)){continue}
            let mut sampled=aetherflow_headless::effects::animated(effect,time);
            if effect.kind=="density_instance"{
                let Ok(Some(placement))=aetherflow_headless::volume_instance::resolve(doc,layer,time) else{continue};
                sampled=placement.source;
                for (id,delta) in [("center_x",100.*placement.offset[0]/doc.composition().width as f64),("center_y",100.*placement.offset[1]/doc.composition().height as f64),("center_z",placement.offset[2])]{
                    let v=aetherflow_headless::effects::parameter(&sampled,id);
                    sampled.params.insert(id.into(),v+delta);
                }
                let span=aetherflow_headless::effects::parameter(&sampled,"span");
                sampled.params.insert("span".into(),span*placement.scale);
            }
            let points=aetherflow_headless::volume::domain_corners(doc,&sampled).map(&project);
            let color=Color32::from_rgb(90,213,238);
            for i in 0..8 {
                let Some(p)=points[i] else{continue};
                for axis in [1,2,4] {
                    if i&axis!=0 {continue}
                    if let Some(q)=points[i|axis]{
                        painter.line_segment([p,q],egui::Stroke::new(2.5,Color32::from_black_alpha(105)));
                        painter.line_segment([p,q],egui::Stroke::new(1.,color));
                    }
                }
                painter.circle_filled(p,2.,color);
            }
        }
    }
    pub(super) fn set_gizmo_mode(&mut self, mode: u8) {
        // An explicit 3D transform mode is also an object-selection tool.
        self.alpha.tool = alpha::Tool::Select;
        self.authoring.comp_gizmo.combined = mode == 3;
        self.authoring.comp_gizmo.rotate = mode == 1;
        self.authoring.comp_gizmo.scale = mode == 2;
    }

    /// A 3D object selection in the four-view workspace is not a path-edit
    /// gesture. Restore the object selection tool rather than leaving a hidden
    /// manipulator behind a pen, vertex, shape or navigation tool.
    pub(super) fn select_tool_for_3d_object(&mut self) {
        if self.authoring.views.enabled && (self.layer().is_some_and(|layer| layer.scene_3d)||self.live_volume_owner(&self.selected).is_some()) {
            self.alpha.tool = alpha::Tool::Select;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn composition_gizmo(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
        origin: egui::Pos2,
        scale: f32,
        clip: Rect,
    ) -> bool {
        let time = self.time();
        self.projected_gizmo(ui, ctx, doc, origin, scale, clip, 0, &|p| {
            aetherflow_headless::scene3d::project_point(doc, p, time)
                .ok()
                .flatten()
                .map(|p| origin + egui::vec2(p[0] as f32, p[1] as f32) * scale)
        })
    }
    pub(super) fn has_selected_native_field(&self,doc:&Document)->bool{
        self.selected_spherical_field(doc).is_some()
    }
    /// Pending camera image: selected field only, not an unrelated
    /// controller transform. This route never captures a pointer.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_held_native_field(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,doc:&Document,
        origin:egui::Pos2,scale:f32,clip:Rect,view:u8,time:Time){
        if !self.viewport_3d_controls{return;}
        if self.alpha.tool!=alpha::Tool::Select||self.gizmo_active()||self.dialog_open(){return;}
        self.spherical_field_view(ui,ctx,doc,origin,scale,clip,view,&|p|{
            aetherflow_headless::scene3d::project_point(doc,p,time).ok().flatten()
                .map(|p|origin+egui::vec2(p[0] as f32,p[1] as f32)*scale)
        },time,false);
    }
    /// Display the same authored object manipulator at the held image's
    /// evaluated pose. No interaction or draft worker in this route.
    pub(super) fn paint_held_composition_gizmo(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,doc:&Document,
        origin:egui::Pos2,scale:f32,clip:Rect,time:Time){
        self.projected_gizmo_at(ui,ctx,doc,origin,scale,clip,0,&|p|{
            aetherflow_headless::scene3d::project_point(doc,p,time).ok().flatten()
                .map(|p|origin+egui::vec2(p[0] as f32,p[1] as f32)*scale)
        },time,false);
    }
    pub(super) fn gizmo_tools(&mut self, ui: &mut egui::Ui) {
        for (mode, icon, label) in [
            (
                3,
                icons::Icon::Cube,
                "Universal 3D · move arrows / rotation rings / scale boxes",
            ),
            (0, icons::Icon::Select, "Move 3D · axis arrows"),
            (1, icons::Icon::Rotate, "Rotate 3D · projected axis rings"),
            (
                2,
                icons::Icon::Scale,
                "Scale 3D · axis boxes / center for uniform scale",
            ),
        ] {
            let selected = if self.authoring.comp_gizmo.combined {
                3
            } else if self.authoring.comp_gizmo.scale {
                2
            } else if self.authoring.comp_gizmo.rotate {
                1
            } else {
                0
            };
            let response=icons::button(ui, icon, selected == mode, label);
            #[cfg(test)]
            ui.data_mut(|data|data.insert_temp(egui::Id::new(("composition-gizmo-mode-button",mode)),response.rect));
            if response.clicked(){self.set_gizmo_mode(mode);}
        }
    }
    /// The corner controls select a transient tool mode; their visibility
    /// depends on the authored selection, not on asynchronous image delivery
    /// or success of projecting that object's pivot. A held/cold image is
    /// still paint-only for scene manipulation; mode selection itself edits
    /// no transform and must not disappear when a next frame is requested.
    pub(super) fn composition_gizmo_toolbar(&mut self,ui:&mut egui::Ui,doc:&Document,clip:Rect,blocked:bool)->bool{
        if !self.viewport_3d_controls{return false;}
        let Some(layer)=doc.composition().layers.iter().find(|layer|layer.id==self.selected
            && ((layer.scene_3d && layer.camera.is_none() && layer.object_transform.is_some())
                || aetherflow_headless::volume_graph::owner_for_layer(doc,&doc.composition().id,&layer.id).is_some())) else{return false;};
        if !clip.is_positive()||self.alpha.tool!=alpha::Tool::Select||
            self.has_selected_native_field(doc)||self.authoring.comp_gizmo.deform_binding.is_some()||
            aetherflow_headless::curve3d::get(doc,layer).is_some(){return false;}
        let toolbar=Rect::from_min_size(clip.min+egui::vec2(8.,8.),egui::vec2(118.,25.));
        ui.scope_builder(egui::UiBuilder::new().id_salt("composition-gizmo-toolbar").max_rect(toolbar),|ui|{
            ui.add_enabled_ui(!blocked&&!self.dialog_open(),|ui|{ui.horizontal(|ui|self.gizmo_tools(ui));});
        });
        ui.ctx().pointer_hover_pos().is_some_and(|p|toolbar.contains(p))
    }
    pub(super) fn gizmo_candidate(&self, layer: &Layer, ctx: &egui::Context) -> Layer {
        let mut result = layer.clone();
        if let Some(d) = self
            .authoring
            .comp_gizmo
            .drag
            .as_ref()
            .filter(|d| d.layer.id == layer.id)
        {
            result.object_transform = Some(value(d, ctx.input(|i|i.pointer.interact_pos()).unwrap_or(d.current)));
            result.tracks.retain(|t| !t.property.starts_with("object"));
        }
        if let Some(value)=self.inspector_object_value(layer){
            result.object_transform=Some(value);
            result.tracks.retain(|t|!t.property.starts_with("object"));
        }
        if let Some(d)=self.authoring.comp_gizmo.instance_array.as_ref().filter(|d|d.layer==layer.id&&self.instance_array_scope_current(d)){
            if let Some(m)=result.modifiers.iter_mut().find(|m|m.id==d.modifier){let _=write_instance_numeric(m,&d.property,d.value,d.time);}
        }
        result
    }
    pub(super) fn clear_known_gizmo_release(&mut self){
        let state=&mut self.authoring.comp_gizmo;
        if let Some(known)=state.known_release.take(){
            if state.drag.as_ref().is_some_and(|d|d.session==known.session&&d.revision==known.revision&&d.layer.id==known.layer){
                state.drag=None;state.invalidate_preview();
            }
        }
    }
    fn known_gizmo_scope_current(&self,known:&KnownGizmoRelease)->bool{
        known.session==self.session.session_id()&&known.revision==self.session.revision()&&known.frame==self.frame&&known.time==self.time()
            &&known.composition==self.session.document().composition().id&&known.layer==self.selected
            &&self.ux.selected.len()<=1&&(self.ux.selected.is_empty()||self.ux.selected.contains(&known.layer))
            &&self.ux.maximized_panel.as_deref()==Some("Composition")&&!self.authoring.views.enabled
            &&!self.alpha.item_view&&!self.region_viewer.active&&self.ramp_pick_viewer.is_none()
            &&self.alpha.tool==alpha::Tool::Select&&!self.dialog_open()&&self.authoring.live_layer.is_none()
            &&self.authoring.comp_gizmo.inspector.is_none()&&self.authoring.comp_gizmo.instance_array.is_none()
            &&self.authoring.comp_gizmo.deform_binding.is_none()&&self.authoring.comp_gizmo.field_drag.is_none()
            &&self.authoring.comp_gizmo.volume_drag.is_none()&&!self.authoring.comp_gizmo.curve_points.active()
            &&self.shown_editor.is_none()&&self.preview_composition.as_ref()==Some(&known.composition)
            &&self.shown.is_some_and(|(sid,_,frame)|sid==known.session&&frame==known.frame)
    }
    pub(super) fn reconcile_known_gizmo_release(&mut self,ctx:&egui::Context){
        // Once the current normal beauty frame arrives, ordinary exact
        // interaction is available and no held-frame witness is needed.
        if !self.gizmo_active()&&self.authoring.comp_gizmo.known_release.as_ref().is_some_and(|k|self.shown==Some((k.session,k.revision,k.frame))){
            self.authoring.comp_gizmo.known_release=None;
        }
        if self.authoring.comp_gizmo.known_release.as_ref().is_some_and(|known|
            !self.known_gizmo_scope_current(known)||self.smart_viewer_is_node()
            ||ctx.input(|i|!i.focused||i.key_pressed(egui::Key::Escape)||i.modifiers.alt||i.key_down(egui::Key::Space))){
            self.clear_known_gizmo_release();
        }
    }
    pub(super) fn held_known_gizmo_current(&mut self,ctx:&egui::Context)->bool{
        self.reconcile_known_gizmo_release(ctx);
        self.authoring.comp_gizmo.known_release.is_some()
    }
    pub(super) fn pending_gizmo_proxy(&self)->bool{
        let s=&self.authoring.comp_gizmo;
        s.is_dragging()&&s.pending.is_some()&&s.pending_key.is_some()&&self.gpu_render_state.is_some()
    }

    pub(super) fn gizmo_active(&self) -> bool {
        self.authoring.comp_gizmo.is_dragging()||self.authoring.comp_gizmo.curve_points.active()
    }
    fn drive_object_draft_preview(&mut self,ctx:&egui::Context,doc:&Document,shown:&Layer,
        base:&aetherflow_headless::document::ObjectTransform,view:u8,dragging:bool){
        let session_id=self.session.session_id();let revision=self.session.revision();
        let frame=self.frame;
        if view <= 1 {
            let current_key = dragging.then(|| {
                if let Some(d)=self.authoring.comp_gizmo.instance_array.as_ref(){return serde_json::to_string(&(d.session,d.revision,d.frame,view,&d.layer,&d.modifier,&d.property,d.value)).unwrap_or_default();}
                if let Some(d)=self.authoring.comp_gizmo.deform_drag.as_ref(){
                    return serde_json::to_string(&(d.session,d.revision,d.frame,view,&d.binding.asset,&d.binding.step,&d.draft)).unwrap_or_default();
                }
                if let Some(d)=self.authoring.comp_gizmo.field_drag.as_ref(){
                    return serde_json::to_string(&(d.session,d.revision,d.frame,view,&d.binding.owner,&d.binding.field,d.draft.center,d.draft.extent,d.draft.rotation)).unwrap_or_default();
                }
                preview_key(
                    session_id,
                    revision,
                    frame,
                    view,
                    shown.object_transform.as_ref().unwrap_or(base),
                )
            });
            // One in-flight draft per gesture. New pointer samples coalesce
            // while it finishes; they never cancel every GPU submission.
            if let Some(rx) = &self.authoring.comp_gizmo.pending {
                match rx.try_recv() {
                    Ok((serial, generation, rendered_view, key, result)) => {
                        self.authoring.comp_gizmo.pending = None;
                        self.authoring.comp_gizmo.pending_key = None;
                        if self.gpu_device_lost.is_none()
                            && self.authoring.comp_gizmo.result_belongs_to_gesture(serial,generation)
                            && dragging
                        {
                            if let Ok(image) = result {
                                match self.present_comp_gizmo_gpu_preview(image) {
                                    Ok(_)=>{
                                        self.authoring.comp_gizmo.preview_key=key;
                                        self.authoring.comp_gizmo.preview_view=Some(rendered_view);
                                    }
                                    Err(error)=>self.status=format!("3D drag preview failed: {error}"),
                                }
                            } else if let Err(error) = result {
                                self.status = format!("3D drag preview failed: {error}");
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.authoring.comp_gizmo.pending = None;
                        self.authoring.comp_gizmo.pending_key = None;
                        self.status =
                            "3D drag preview worker stopped before returning a frame".into();
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            if !dragging {
                if self.authoring.comp_gizmo.release_bridge.is_none()
                    && (!self.authoring.comp_gizmo.preview_key.is_empty()
                    || self.authoring.comp_gizmo.pending_key.is_some())
                {
                    self.authoring.comp_gizmo.invalidate_preview();
                }
            } else {
                let key = current_key.unwrap_or_default();
                if self.gpu_device_lost.is_none() && self.gpu_render_state.is_some()
                    && self.authoring.comp_gizmo.pending.is_none()
                    && self.authoring.comp_gizmo.attempted_key != key
                {
                    self.authoring.comp_gizmo.attempted_key = key.clone();
                    let _prepare=aetherflow_headless::profile_capture::scope("Studio / admitted object draft preparation");
                    let mut draft = doc.clone();
                    if let Some(d)=self.authoring.comp_gizmo.deform_drag.as_ref(){
                        if !write_locator_step(&mut draft,&d.binding,&d.draft){return;}
                    } else if let Some(l) = draft
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == shown.id)
                    {
                        *l = shown.clone();
                    }
                    if shown.modifiers.iter().any(aetherflow_headless::mograph::uses_matrix3d){editor::feature(&mut draft,aetherflow_headless::mograph::MATRIX_3D_FEATURE);}
                    let (tx, rx) = mpsc::sync_channel(1);
                    self.authoring.comp_gizmo.pending = Some(rx);
                    let serial = self.authoring.comp_gizmo.serial;
                    let generation = self
                        .authoring
                        .comp_gizmo
                        .preview_generation
                        .fetch_add(1, AtomicOrdering::AcqRel)
                        .wrapping_add(1);
                    self.authoring.comp_gizmo.pending_key = Some(key.clone());
                    // 3D transform drafts always use the same adaptive
                    // motion proxy as camera gestures.
                    let stage=preview::AdaptiveStage::Proxy;
                    let idle_divisor=preview::divisor(self.ux.prefs.preview_divisor);
                    let layout=self.viewport_layout_for_document(&draft);
                    let hardware=self.viewport_hardware_for_document(&draft);
                    let divisor=stage.viewport_divisor(idle_divisor,layout);
                    let native_reduced_supported=render::adaptive_native_3d_supported(&draft);
                    let profile_context=PreviewRequestContext{
                        mode:if layout{"layout"}else if hardware{"fast_preview"}else{"auto"},route:if self.authoring.comp_gizmo.field_drag.is_some(){"mograph_field_draft"}else if self.authoring.comp_gizmo.deform_drag.is_some(){"deformer_locator_draft"}else if self.authoring.comp_gizmo.instance_array.is_some(){"instance_array_draft"}else if self.authoring.comp_gizmo.inspector.is_some(){"inspector_object_draft"}else{"gizmo_draft"},effective_stage:stage.viewport_label(divisor),idle_divisor,
                        adaptive_admitted:true,native_reduced_supported,interaction:true,deferrable_refinement:false,
                        reason:if native_reduced_supported{"eligible"}else{"compatibility_full_raster"},
                    };
                    stage.apply(&mut draft);
                    aetherflow_headless::scene_render_settings::request_closed_relief_motion(&mut draft);
                    if hardware{aetherflow_headless::scene_render_settings::request_hardware_viewport(&mut draft,self.viewport_hardware_fog);}
                    if layout{
                        aetherflow_headless::scene_render_settings::request_layout_viewport(&mut draft);
                        aetherflow_headless::scene_render_settings::request_layout_fog_preview(&mut draft,self.viewport_layout_fog);
                        aetherflow_headless::scene_render_settings::request_layout_contact(&mut draft,self.viewport_layout_contact[0],self.viewport_layout_contact[1]);
                        if self.viewport_layout_lod{
                            let zoom=if self.authoring.views.enabled{
                                self.authoring.views.navigation[0].zoom
                            }else{self.zoom};
                            aetherflow_headless::scene_render_settings::request_layout_motion_lod(
                                &mut draft,(zoom as f64*ctx.pixels_per_point() as f64).max(1.));
                        }
                    }
                    // Independent wireframe overlay is hidden during drag and refreshed on release; never bake edges into the moving beauty frame.
                    let preview_generation = self.authoring.comp_gizmo.preview_generation.clone();
                    let repaint = ctx.clone();
                    let capture=self.profiler.capture.clone();
                    let started=Instant::now();
                    std::thread::spawn(move || {
                        let cancelled =
                            || preview_generation.load(AtomicOrdering::Acquire) != generation;
                        let result = render_drag_preview_profiled(&draft,frame,divisor,revision,&capture,profile_context,started,&cancelled);
                        let _ = tx.send((serial, generation, view, key, result));
                        repaint.request_repaint();
                    });
                }
            }
        }
    }

    /// Direct composition-instance modifier frame. The persisted locator is
    /// source-local; the editor presents it through the actual instance
    /// affine, never by moving the layer or by introducing helper geometry.
    #[allow(clippy::too_many_arguments)]
    fn deformation_locator_view(
        &mut self,ui:&mut egui::Ui,ctx:&egui::Context,doc:&Document,
        layer:&Layer,view:u8,clip:Rect,project:&dyn Fn([f64;3])->Option<egui::Pos2>,
    )->Option<bool>{
        let eligible=layer.scene_3d&&layer.spatial_coordinates&&layer.modifiers.is_empty()
            &&aetherflow_headless::parenting3d::link(doc,&layer.id).is_none()
            &&aetherflow_headless::parenting::link(doc,&layer.id).is_none()
            &&!aetherflow_headless::mograph3d::generator(layer);
        let asset=layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|a.id==*id));
        let Some((asset,stack))=asset.and_then(|a|match aetherflow_headless::geometry::recipe(a){
            Some(aetherflow_headless::geometry::Geometry::Deform(stack)) if eligible=>Some((a,stack)),_=>None
        })else{
            if self.authoring.comp_gizmo.deform_binding.take().is_some(){self.authoring.comp_gizmo.deform_drag=None;self.authoring.comp_gizmo.invalidate_preview();}
            return None
        };
        if self.authoring.comp_gizmo.deform_binding.as_ref().is_some_and(|b|b.layer!=layer.id||b.asset!=asset.id||!stack.steps.iter().any(|s|s.id==b.step)){
            self.authoring.comp_gizmo.deform_binding=None;self.authoring.comp_gizmo.deform_drag=None;self.authoring.comp_gizmo.invalidate_preview();
        }
        let selector=Rect::from_min_size(clip.min+egui::vec2(134.,8.),egui::vec2(180.,25.));
        let mut selection=self.authoring.comp_gizmo.deform_binding.as_ref().map(|b|b.step.clone());
        let mut toolbar_busy=false;
        if view<=1{
            ui.scope_builder(egui::UiBuilder::new().max_rect(selector),|ui|{
                let display=selection.as_ref().and_then(|id|stack.steps.iter().find(|s|s.id==*id)).map(|s|format!("Locator · {:?}",s.kind)).unwrap_or("Modifier locator…".into());
                let response=egui::ComboBox::from_id_salt(("deform-locator",layer.id.as_str(),view)).width(168.).selected_text(display).show_ui(ui,|ui|{
                    ui.selectable_value(&mut selection,None,"Object controls");
                    for (index,step) in stack.steps.iter().enumerate(){ui.selectable_value(&mut selection,Some(step.id.clone()),format!("{} · {:?} locator",index+1,step.kind));}
                });
                toolbar_busy=response.response.hovered()||response.response.clicked()||response.inner.is_some();
            });
        }
        let chosen=selection.map(|step|DeformBinding{layer:layer.id.clone(),asset:asset.id.clone(),step});
        if chosen!=self.authoring.comp_gizmo.deform_binding{
            self.authoring.comp_gizmo.deform_binding=chosen;self.authoring.comp_gizmo.deform_drag=None;
            self.authoring.comp_gizmo.invalidate_preview();self.set_gizmo_mode(0);
        }
        let Some(binding)=self.authoring.comp_gizmo.deform_binding.clone()else{return toolbar_busy.then_some(true)};
        let base=match locator_source_step(doc,&binding){Some(s)=>s.clone(),None=>return None};
        let object=aetherflow_headless::rigging::evaluated_transform(doc,layer,self.time()).ok().flatten()?;
        if object.scale.iter().any(|v|v.abs()<1e-6){return Some(toolbar_busy);}
        if let Some(d)=self.authoring.comp_gizmo.deform_drag.as_mut(){
            if d.view==view{if let Some(p)=ctx.input(|i|i.pointer.interact_pos()){d.update(p);}}
        }
        let step=self.authoring.comp_gizmo.deform_drag.as_ref().map_or(base.clone(),|d|d.draft.clone());
        let source_scale=aetherflow_headless::primitives::source_scale(asset);
        let world=|p|locator_object_point(p,&object,source_scale);
        let local=|p|{let r=aetherflow_headless::deformation::rotate(p,step.rotation,false);std::array::from_fn(|i|r[i]+step.position[i])};
        let center=project(world(step.position))?;
        let painter=ui.painter().with_clip_rect(clip);
        let lower=project(world(local([0.,step.lower,0.])));let upper=project(world(local([0.,step.upper,0.])));
        let guide=Color32::from_rgb(75,220,220);
        painter.circle_stroke(center,5.,egui::Stroke::new(1.5,guide));
        painter.text(center+egui::vec2(10.,-13.),egui::Align2::LEFT_CENTER,format!("{:?} locator",step.kind),egui::FontId::proportional(12.),guide);
        if view<=1{
            let toolbar=Rect::from_min_size(clip.min+egui::vec2(8.,8.),egui::vec2(124.,25.));
            ui.scope_builder(egui::UiBuilder::new().max_rect(toolbar),|ui|{
                ui.horizontal(|ui|{
                    if ui.selectable_label(!self.authoring.comp_gizmo.rotate,"Move").clicked(){self.set_gizmo_mode(0);}
                    if ui.selectable_label(self.authoring.comp_gizmo.rotate,"Rotate").clicked(){self.set_gizmo_mode(1);}
                });
            });
            toolbar_busy|=ctx.pointer_hover_pos().is_some_and(|p|toolbar.contains(p)||selector.contains(p));
        }
        let pointer=ctx.pointer_hover_pos().filter(|p|clip.contains(*p));
        let mut candidates:Vec<(f32,DeformHandle)>=Vec::new();
        let colors=[Color32::from_rgb(235,62,62),Color32::from_rgb(66,205,105),Color32::from_rgb(76,145,255)];
        if let (Some(lo),Some(hi))=(lower,upper){
            painter.line_segment([lo,hi],egui::Stroke::new(1.6,guide));
            for (point,y,is_lower) in [(lo,step.lower,true),(hi,step.upper,false)]{
                painter.rect_filled(Rect::from_center_size(point,Vec2::splat(8.)),1.,guide);
                painter.text(point+egui::vec2(8.,0.),egui::Align2::LEFT_CENTER,if is_lower{"Lower"}else{"Upper"},egui::FontId::proportional(11.),guide);
                let derivative=project(world(local([0.,y+1.,0.]))).map(|p|p-point).unwrap_or(Vec2::ZERO);let ppu=derivative.length();
                if ppu>0.01{if let Some(p)=pointer{let dist=p.distance(point);if dist<8.{candidates.push((dist,DeformHandle::Limit{lower:is_lower,direction:derivative/ppu,ppu}));}}}
            }
        }
        for axis in 0..3{
            if self.authoring.comp_gizmo.rotate{
                // Euler component rings use later component rotations, as
                // ordinary native object gizmos do; source affine follows.
                let(a,b)=((axis+1)%3,(axis+2)%3);let mut basis=[[0.;3];2];basis[0][a]=1.;basis[1][b]=1.;
                let mut later=step.rotation;for i in 0..=axis{later[i]=0.;}
                for v in &mut basis{*v=aetherflow_headless::deformation::rotate(*v,later,false);}
                let ppu=basis.iter().filter_map(|v|project(world(std::array::from_fn(|i|step.position[i]+v[i]))).map(|p|(p-center).length())).fold(0f32,f32::max);
                if ppu<0.01{continue}let radius=50./ppu as f64;let mut ring=Vec::with_capacity(128);
                for j in 0..128{let(sn,cs)=(j as f64*std::f64::consts::TAU/128.).sin_cos();if let Some(p)=project(world(std::array::from_fn(|i|step.position[i]+radius*(basis[0][i]*cs+basis[1][i]*sn)))){ring.push(p);}}
                if ring.len()!=128{continue}
                let mut closed=ring.clone();closed.push(ring[0]);painter.add(egui::Shape::line(closed.clone(),egui::Stroke::new(2.,colors[axis])));
                if let Some(p)=pointer{let dist=closed.windows(2).map(|w|segment_distance(p,w[0],w[1])).fold(f32::INFINITY,f32::min);if dist<5.{candidates.push((dist,DeformHandle::Rotate{axis,previous:ring_angle(&ring,p),ring,accumulated:0.}));}}
            }else{
                let mut q=step.position;q[axis]+=1.;let delta=project(world(q)).map(|p|p-center).unwrap_or(Vec2::ZERO);let ppu=delta.length();
                if ppu<0.01{continue}let direction=delta/ppu;let end=center+direction*66.;
                draw_axis_arrow(&painter,center,direction,end,colors[axis],2.);
                if let Some(p)=pointer{let dist=segment_distance(p,center+direction*11.,end);if dist<6.{candidates.push((dist,DeformHandle::Translate{axis,direction,ppu}));}}
            }
        }
        let mut busy=toolbar_busy||self.authoring.comp_gizmo.deform_drag.is_some()||!candidates.is_empty();
        if !candidates.is_empty(){ctx.set_cursor_icon(egui::CursorIcon::Grab);}
        if !toolbar_busy&&self.authoring.comp_gizmo.deform_drag.is_none()&&ctx.input(|i|i.pointer.primary_pressed()){
            if let (Some(p),Some((_,handle)))=(pointer,candidates.into_iter().min_by(|a,b|a.0.total_cmp(&b.0))){
                self.authoring.comp_gizmo.serial=self.authoring.comp_gizmo.serial.wrapping_add(1);self.authoring.comp_gizmo.invalidate_preview();
                self.authoring.comp_gizmo.deform_drag=Some(DeformDrag{binding:binding.clone(),view,session:self.session.session_id(),revision:self.session.revision(),frame:self.frame,time:self.time(),start:p,base:base.clone(),draft:base,handle,precision:if ctx.input(|i|i.modifiers.shift){0.1}else{1.}});
                self.playing=false;busy=true;
            }
        }
        let dragging=self.authoring.comp_gizmo.deform_drag.is_some();
        self.drive_object_draft_preview(ctx,doc,layer,&object,view,dragging);
        if self.authoring.comp_gizmo.deform_drag.as_ref().is_some_and(|d|d.view==view)&&ctx.input(|i|i.pointer.primary_released()){
            if let Some(d)=self.authoring.comp_gizmo.deform_drag.take(){
                if d.draft!=d.base{
                    let mut next=self.session.snapshot().document;
                    if write_locator_step(&mut next,&d.binding,&d.draft){
                        match next.validate(){Ok(())=>self.apply(vec![Command::ReplaceDocument{document:next}]),Err(e)=>self.status=e.to_string()}
                    }
                }
                self.bridge_gizmo_commit(d.session,d.revision,d.frame,doc.composition().id.clone());
            }
        }
        if dragging{ctx.request_repaint();}
        Some(busy)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn projected_gizmo(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
        origin: egui::Pos2,
        scale: f32,
        clip: Rect,
        view: u8,
        project: &dyn Fn([f64; 3]) -> Option<egui::Pos2>,
    ) -> bool {
        self.projected_gizmo_at(ui,ctx,doc,origin,scale,clip,view,project,self.time(),true)
    }

    #[allow(clippy::too_many_arguments)]
    fn projected_gizmo_at(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,doc:&Document,
        origin:egui::Pos2,scale:f32,clip:Rect,view:u8,project:&dyn Fn([f64;3])->Option<egui::Pos2>,
        time:Time,interactive:bool)->bool{
        if !self.viewport_3d_controls{return false;}
        if interactive{self.reconcile_inspector_object_drag(ctx,false);self.authoring.comp_gizmo.curve_points.scope_layer(&self.selected);
            if self.alpha.tool!=alpha::Tool::Select||self.dialog_open()||ctx.input(|i|i.key_down(egui::Key::Space)||i.modifiers.alt||!i.focused){self.authoring.comp_gizmo.curve_points.cancel();}}
        else if self.gizmo_active()||self.alpha.tool!=alpha::Tool::Select||self.dialog_open()
            ||self.authoring.comp_gizmo.deform_binding.is_some()
            ||ctx.input(|i| i.key_down(egui::Key::Space)||i.modifiers.alt){return false;}
        let frame = self.frame;
        let (session,revision)=(self.session.session_id(),self.session.revision());
        if interactive{
        if self.authoring.comp_gizmo.drag.as_ref().is_some_and(|d| {
            d.session != session
                || d.revision != revision
                || d.frame != frame
                || d.time != time
        }) || ctx.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused)
        {
            self.authoring.comp_gizmo.drag = None;
            self.authoring.comp_gizmo.invalidate_preview();
        }
        if self.authoring.comp_gizmo.deform_drag.as_ref().is_some_and(|d|
            d.session!=session||d.revision!=revision||d.frame!=frame||d.time!=time||d.binding.layer!=self.selected)
            ||ctx.input(|i|i.key_pressed(egui::Key::Escape)||!i.focused){
            if self.authoring.comp_gizmo.deform_drag.take().is_some(){self.authoring.comp_gizmo.invalidate_preview();}
            if ctx.input(|i|i.key_pressed(egui::Key::Escape)){self.authoring.comp_gizmo.deform_binding=None;}
        }
        if self.authoring.comp_gizmo.field_drag.as_ref().is_some_and(|d|!self.field_drag_scope_current(d))
            || ctx.input(|i|i.key_pressed(egui::Key::Escape)||!i.focused){
            if self.authoring.comp_gizmo.field_drag.take().is_some(){self.authoring.comp_gizmo.invalidate_preview();}
        }
        }
        let inspector_drag=self.authoring.comp_gizmo.inspector.is_some()||self.authoring.comp_gizmo.instance_array.is_some();
        if interactive && !inspector_drag && (self.alpha.tool != alpha::Tool::Select
            || ctx.input(|i| i.key_down(egui::Key::Space) || i.modifiers.alt))
        {
            self.authoring.comp_gizmo.drag = None;
            self.authoring.comp_gizmo.deform_drag=None;
            self.authoring.comp_gizmo.field_drag=None;
            self.authoring.comp_gizmo.volume_drag=None;
            self.authoring.comp_gizmo.invalidate_preview();
            return false;
        }
        if !inspector_drag&&self.authoring.comp_gizmo.drag.is_none()&&self.authoring.comp_gizmo.deform_drag.is_none(){
            if let Some(busy)=self.volume_world_view(ui,ctx,doc,clip,view,project,time,interactive){return busy;}
            if let Some(busy)=self.spherical_field_view(ui,ctx,doc,origin,scale,clip,view,project,time,interactive){return busy;}
        }
        let Some(layer) = self.layer().filter(|l| l.scene_3d && l.camera.is_none() && evaluate::layer_enabled_in_scope(doc,l,time)) else {
            if interactive{
                self.authoring.comp_gizmo.curve_points.cancel();
                self.authoring.comp_gizmo.drag = None;
                self.authoring.comp_gizmo.deform_drag = None;
                self.authoring.comp_gizmo.invalidate_preview();
            }
            return false;
        };
        if aetherflow_headless::rigging::owns(doc,&layer.id){if interactive{self.authoring.comp_gizmo.drag=None;}return false;}
        // Group member markers are world-space, but ordinary manipulator
        // writes local axes. Until the inverse group drag route is qualified,
        // individual authored local transforms remain editable in Inspector.
        if layer.light.is_some()&&aetherflow_headless::light_graph::graph_member(doc,&doc.composition().id,&layer.id).ok().flatten().is_some(){
            if interactive{self.authoring.comp_gizmo.drag=None;}
            return false;
        }
        if interactive&&aetherflow_headless::curve3d::get(doc,&layer).is_none(){self.authoring.comp_gizmo.curve_points.cancel();}
        if !interactive && aetherflow_headless::curve3d::get(doc,&layer).is_some(){return false;}
        if interactive && !inspector_drag && self.authoring.comp_gizmo.drag.is_none(){
            if let Some(busy)=self.deformation_locator_view(ui,ctx,doc,&layer,view,clip,project){return busy;}
            if let Some(active)=self.spatial_curve_view(ui,doc,&layer,view,clip,project){return active;}
            if aetherflow_headless::mograph3d::generator(&layer){
                self.spatial_placement_view(ui,doc,&layer,clip,project);
            }
        }
        if interactive && self
            .authoring
            .comp_gizmo
            .drag
            .as_ref()
            .is_some_and(|d| d.layer.id != layer.id)
        {
            self.authoring.comp_gizmo.drag = None;
            self.authoring.comp_gizmo.invalidate_preview();
        }
        let Ok(Some(base)) = evaluate::object_transform(&layer, time) else {
            return false;
        };
        if interactive{if let Some(d)=self.authoring.comp_gizmo.drag.as_mut(){
            if let Some(pointer)=ctx.input(|i|i.pointer.interact_pos()){
                d.current=pointer;
                if d.view==view && !d.ring.is_empty(){
                    let angle=ring_angle_near(&d.ring,pointer,Some(d.angle));
                    let delta=(angle-d.angle+std::f64::consts::PI)
                        .rem_euclid(std::f64::consts::TAU)-std::f64::consts::PI;
                    d.accumulated+=delta;d.angle=angle;
                }
            }
        }}
        let dragging = interactive&&self.authoring.comp_gizmo.is_dragging();
        let shown=if interactive{self.gizmo_candidate(&layer,ctx)}else{layer.clone()};
        if interactive{self.drive_object_draft_preview(ctx,doc,&shown,&base,view,dragging);}
        // MoGraph's native selection geometry constructs every instance
        // cage. Held preview already paints those cages separately; its
        // manipulator only needs the same controller world pivot.
        let selection=|layer:&Layer|{
            if !interactive&&aetherflow_headless::mograph3d::generator(layer){
                aetherflow_headless::curve3d::world(doc,layer,time).map(|world|
                    (vec![],vec![],aetherflow_headless::parenting3d::point(world,[0.;3])))
            }else{aetherflow_headless::scene3d::selection_geometry(doc,layer,time)}
        };
        let Ok((vertices,edges,pivot))=selection(&shown) else{return false;};
        let Some(center) = project(pivot).or_else(|| {
            selection(&layer)
                .ok()
                .and_then(|(_, _, p)| project(p))
        }) else {
            return false;
        };
        let painter = ui.painter().with_clip_rect(clip);
        // Image presentation occurs in the normal viewer paint pass before
        // overlays; the completed draft is never drawn over its own cages.
        if interactive{for edge in edges {
            if let (Some(a), Some(b)) = (project(vertices[edge[0]]), project(vertices[edge[1]])) {
                painter.line_segment([a, b], egui::Stroke::new(1.5, Color32::LIGHT_BLUE));
            }
        }}
        let toolbar = Rect::from_min_size(clip.min + egui::vec2(8., 8.), egui::vec2(118., 25.));
        let mut busy =
            dragging || (interactive && view == 0 && ctx.pointer_hover_pos().is_some_and(|p| toolbar.contains(p)));
        let mut world_axes = [[0.; 3]; 3];
        let base_pivot = selection(&layer)
            .ok()
            .map(|(_, _, p)| p)
            .unwrap_or(pivot);
        for (axis, world_axis) in world_axes.iter_mut().enumerate() {
            let mut displaced = layer.clone();
            let mut offset = base.clone();
            offset.position[axis] += 1.;
            displaced.object_transform = Some(offset);
            displaced
                .tracks
                .retain(|t| !t.property.starts_with("object"));
            if let Ok((_, _, p)) = selection(&displaced) {
                *world_axis = std::array::from_fn(|i| p[i] - base_pivot[i]);
            }
        }
        let combined = self.authoring.comp_gizmo.combined;
        // Native spatial mesh rotation is evaluated in source coordinates
        // and THEN reflected into canvas Y-down (scene3d::base_vertex).
        // Translation is already in canvas coordinates. Legacy mesh
        // translation includes this sign in world_axes itself; flat layers,
        // extruded text and lights do not have the mesh reflection.
        let spatial_mesh=layer.spatial_coordinates && layer.source.as_ref()
            .is_some_and(|id|doc.assets.iter().any(|asset|&asset.id==id&&asset.kind=="mesh"));
        'handles: for axis in 0..3 {
            for kind in 0..3 {
                if !combined
                    && kind
                        != (if self.authoring.comp_gizmo.scale {
                            2
                        } else if self.authoring.comp_gizmo.rotate {
                            1
                        } else {
                            0
                        })
                {
                    continue;
                }
                // Match Blender's familiar object-gizmo palette and keep it saturated
                // enough to read over both light and dark footage.
                let color = [
                    Color32::from_rgb(235, 62, 62),
                    Color32::from_rgb(66, 205, 105),
                    Color32::from_rgb(76, 145, 255),
                ][axis];
                let rotate = kind == 1;
                let scaling = kind == 2;
                let mut local = [0.; 3];
                local[axis] = 1.;
                if scaling {
                    for k in 0..3 {
                        let (a, b) = [(1, 2), (2, 0), (0, 1)][k];
                        let (sn, cs) = base.rotation[k].to_radians().sin_cos();
                        let x = local[a] * cs - local[b] * sn;
                        local[b] = local[a] * sn + local[b] * cs;
                        local[a] = x;
                    }
                }
                let axis_world: [f64; 3] =
                    std::array::from_fn(|i| (0..3).map(|k| local[k] * world_axes[k][i]).sum());
                let delta = project(std::array::from_fn(|i| pivot[i] + axis_world[i] * 16.))
                    .map(|p| (p - center) / 16.)
                    .unwrap_or(Vec2::ZERO);
                let pointer = if interactive{ctx.pointer_hover_pos()}else{None};
                let direction = delta.normalized();
                let ppu = if scaling { 1. } else { delta.length() };
                let mut ring = Vec::new();
                let near = if rotate {
                    // Euler component axis: rotate the perpendicular basis by the later
                    // Euler rotations, then by the layer's inherited coordinate basis.
                    let a = (axis + 1) % 3;
                    let b = (axis + 2) % 3;
                    let mut basis = [[0.; 3]; 2];
                    basis[0][a] = 1.;
                    basis[1][b] = 1.;
                    for v in &mut basis {
                        for k in axis + 1..3 {
                            let (a, b) = [(1, 2), (2, 0), (0, 1)][k];
                            let (sn, cs) = base.rotation[k].to_radians().sin_cos();
                            let x = v[a] * cs - v[b] * sn;
                            v[b] = v[a] * sn + v[b] * cs;
                            v[a] = x;
                        }
                        if spatial_mesh {v[1] = -v[1];}
                        *v = std::array::from_fn(|i| (0..3).map(|k| v[k] * world_axes[k][i]).sum());
                    }
                    // One common normalization preserves inherited nonuniform
                    // coordinate scaling; normalizing each vector separately
                    // changes the ring's angle-to-geometry correspondence.
                    let norm=basis.iter().map(|v|v.iter().map(|x|x*x).sum::<f64>().sqrt()).fold(0.,f64::max);
                    if !norm.is_finite() || norm<1e-9 {continue;}
                    for v in &mut basis {for x in v {*x/=norm;}}
                    let screen_unit = basis
                        .iter()
                        .filter_map(|v| {
                            project(std::array::from_fn(|i| pivot[i] + v[i]))
                                .map(|p| (p - center).length())
                        })
                        .fold(0_f32, f32::max);
                    if screen_unit < 1e-5 {
                        continue;
                    }
                    let radius = 52. / screen_unit as f64;
                    for j in 0..128 {
                        let (sn, cs) = (j as f64 * std::f64::consts::TAU / 128.).sin_cos();
                        if let Some(p) = project(std::array::from_fn(|i| {
                            pivot[i] + radius * (basis[0][i] * cs + basis[1][i] * sn)
                        })) {
                            ring.push(p);
                        }
                    }
                    if ring.len() != 128 {
                        continue;
                    }
                    let mut points = ring.clone();
                    points.push(ring[0]);
                    let near = pointer.is_some_and(|p| {
                        points
                            .windows(2)
                            .any(|w| segment_distance(p, w[0], w[1]) < 5.)
                    });
                    painter.add(egui::Shape::line(
                        points,
                        egui::Stroke::new(if near { 3. } else { 2. }, color),
                    ));
                    near
                } else {
                    if delta.length() < 0.01 {
                        continue;
                    }
                    let end = center
                        + direction
                            * if combined {
                                if scaling {
                                    38.
                                } else {
                                    78.
                                }
                            } else {
                                64.
                            };
                    let near = pointer.is_some_and(|p| {
                        segment_distance(
                            p,
                            center + direction * if combined && !scaling { 60. } else { 14. },
                            end,
                        ) < 6.
                    });
                    #[cfg(test)]ctx.data_mut(|d|d.insert_temp(egui::Id::new(("known-object-gizmo-handle",view,kind as usize,axis)),(end,end+direction*24.)));
                    if scaling {
                        painter.line_segment(
                            [center + direction * 10., end - direction * 7.],
                            egui::Stroke::new(if near { 3. } else { 2. }, color),
                        );
                        painter.rect_filled(
                            Rect::from_center_size(end, Vec2::splat(if near { 12. } else { 10. })),
                            1.,
                            color,
                        );
                        painter.rect_stroke(
                            Rect::from_center_size(end, Vec2::splat(if near { 12. } else { 10. })),
                            1.,
                            egui::Stroke::new(1., Color32::from_white_alpha(180)),
                            egui::StrokeKind::Inside,
                        );
                    } else {
                        draw_axis_arrow(
                            &painter,
                            center,
                            direction,
                            end,
                            color,
                            if near { 3. } else { 2. },
                        );
                    }
                    near
                };
                if near && pointer.is_some_and(|p| clip.contains(p)) {
                    busy = true;
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    if !self.authoring.comp_gizmo.is_dragging() && ctx.input(|i| i.pointer.primary_pressed()) {
                        self.authoring.comp_gizmo.serial =
                            self.authoring.comp_gizmo.serial.wrapping_add(1);
                        self.authoring.comp_gizmo.invalidate_preview();
                        self.authoring.comp_gizmo.drag = Some(Drag {
                            layer: layer.clone(),
                            view,
                            plane: None,
                            scaling,
                            angle: ring_angle(&ring, pointer.unwrap()),
                            ring,
                            accumulated: 0.,
                            precision: if ctx.input(|i| i.modifiers.shift) {
                                0.1
                            } else {
                                1.
                            },
                            axis,
                            rotate,
                            start: pointer.unwrap(),
                            current:pointer.unwrap(),
                            direction,
                            pixels_per_unit: ppu,
                            value: base.clone(),
                            session: session,
                            revision: revision,
                            frame,
                            time,
                        });
                        self.playing = false;
                        break 'handles;
                    }
                }
            }
        }
        // Blender-style plane handles sit between axis arrows and move along the
        // corresponding pair of axes. The existing drag solver already supports this.
        if !self.authoring.comp_gizmo.rotate && !self.authoring.comp_gizmo.scale {
            let screen: [Vec2; 3] = std::array::from_fn(|axis| {
                project(std::array::from_fn(|i| {
                    pivot[i] + world_axes[axis][i] * 16.
                }))
                .map(|p| (p - center) / 16.)
                .unwrap_or(Vec2::ZERO)
            });
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let Some(axis_a) = try_normalize(screen[a]) else {
                    continue;
                };
                let Some(axis_b) = try_normalize(screen[b]) else {
                    continue;
                };
                if (axis_a.x*axis_b.y-axis_a.y*axis_b.x).abs()<0.15
                    || screen[a].length()<0.01 || screen[b].length()<0.01 {continue;}
                let handle_center = center + axis_a * 20. + axis_b * 20.;
                let corners = [
                    handle_center - axis_a * 5. - axis_b * 5.,
                    handle_center + axis_a * 5. - axis_b * 5.,
                    handle_center + axis_a * 5. + axis_b * 5.,
                    handle_center - axis_a * 5. + axis_b * 5.,
                ];
                let ca = [
                    Color32::from_rgb(235, 62, 62),
                    Color32::from_rgb(66, 205, 105),
                    Color32::from_rgb(76, 145, 255),
                ][a];
                let cb = [
                    Color32::from_rgb(235, 62, 62),
                    Color32::from_rgb(66, 205, 105),
                    Color32::from_rgb(76, 145, 255),
                ][b];
                let color = Color32::from_rgb(
                    ((ca.r() as u16 + cb.r() as u16) / 2) as u8,
                    ((ca.g() as u16 + cb.g() as u16) / 2) as u8,
                    ((ca.b() as u16 + cb.b() as u16) / 2) as u8,
                );
                let pointer = if interactive{ctx.pointer_hover_pos()}else{None};
                let near =
                    pointer.is_some_and(|p| p.distance(handle_center) < 9. && clip.contains(p));
                painter.add(egui::Shape::convex_polygon(
                    corners.to_vec(),
                    color.gamma_multiply(if near { 0.9 } else { 0.65 }),
                    egui::Stroke::new(if near { 2. } else { 1. }, Color32::WHITE),
                ));
                if near {
                    busy = true;
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                    if !self.authoring.comp_gizmo.is_dragging() && ctx.input(|i| i.pointer.primary_pressed()) {
                        let start = pointer.unwrap();
                        let pixels_per_unit = screen[a].length().max(1e-4);
                        self.authoring.comp_gizmo.serial =
                            self.authoring.comp_gizmo.serial.wrapping_add(1);
                        self.authoring.comp_gizmo.invalidate_preview();
                        self.authoring.comp_gizmo.drag = Some(Drag {
                            layer: layer.clone(),
                            view,
                            plane: Some((b, screen[b])),
                            scaling: false,
                            ring: vec![],
                            angle: 0.,
                            accumulated: 0.,
                            precision: if ctx.input(|i| i.modifiers.shift) {
                                0.1
                            } else {
                                1.
                            },
                            axis: a,
                            rotate: false,
                            start,
                            current:start,
                            direction: screen[a] / pixels_per_unit,
                            pixels_per_unit,
                            value: base.clone(),
                            session: session,
                            revision: revision,
                            frame,
                            time,
                        });
                        self.playing = false;
                    }
                }
            }
        }
        // The center moves in the most stable visible coordinate plane.
        if !self.authoring.comp_gizmo.scale && !self.authoring.comp_gizmo.rotate && !combined {
            let screen: [Vec2; 3] = std::array::from_fn(|a| {
                project(std::array::from_fn(|i| pivot[i] + world_axes[a][i] * 16.))
                    .map(|p| (p - center) / 16.)
                    .unwrap_or(Vec2::ZERO)
            });
            let pair = [(0, 1), (0, 2), (1, 2)]
                .into_iter()
                .max_by(|(a, b), (c, d)| {
                    let det = |a: usize, b: usize| {
                        (screen[a].x * screen[b].y - screen[a].y * screen[b].x).abs()
                    };
                    det(*a, *b).total_cmp(&det(*c, *d))
                })
                .unwrap();
            let (a, b) = pair;
            let det = screen[a].x * screen[b].y - screen[a].y * screen[b].x;
            painter.circle_filled(center, 3., Color32::WHITE);
            painter.circle_stroke(center, 8., egui::Stroke::new(2., Color32::WHITE));
            if interactive && det.abs()>1e-8 && screen[a].length()>=0.01 && screen[b].length()>=0.01
                && det.abs()/(screen[a].length()*screen[b].length())>=0.15
                && ctx
                    .pointer_hover_pos()
                    .is_some_and(|p| clip.contains(p) && p.distance(center) < 9.)
            {
                busy = true;
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
                if !self.authoring.comp_gizmo.is_dragging() && ctx.input(|i| i.pointer.primary_pressed()) {
                    self.authoring.comp_gizmo.serial=self.authoring.comp_gizmo.serial.wrapping_add(1);
                    self.authoring.comp_gizmo.invalidate_preview();
                    self.authoring.comp_gizmo.drag = Some(Drag {
                        layer: layer.clone(),
                        view,
                        plane: Some((b, screen[b])),
                        scaling: false,
                        ring: vec![],
                        angle: 0.,
                        accumulated: 0.,
                        precision: if ctx.input(|i| i.modifiers.shift) {
                            0.1
                        } else {
                            1.
                        },
                        axis: a,
                        rotate: false,
                        start: ctx.pointer_hover_pos().unwrap(),
                        current:ctx.pointer_hover_pos().unwrap(),
                        direction: screen[a].normalized(),
                        pixels_per_unit: screen[a].length(),
                        value: base.clone(),
                        session: session,
                        revision: revision,
                        frame,
                        time,
                    });
                    self.playing=false;
                }
            }
        }
        if self.authoring.comp_gizmo.scale || combined {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::splat(13.)),
                1.,
                egui::Stroke::new(2., Color32::WHITE),
                egui::StrokeKind::Inside,
            );
            if interactive && ctx
                .pointer_hover_pos()
                .is_some_and(|p| clip.contains(p) && p.distance(center) < 9.)
            {
                busy = true;
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
                if !self.authoring.comp_gizmo.is_dragging() && ctx.input(|i| i.pointer.primary_pressed()) {
                    self.authoring.comp_gizmo.serial=self.authoring.comp_gizmo.serial.wrapping_add(1);
                    self.authoring.comp_gizmo.invalidate_preview();
                    self.authoring.comp_gizmo.drag = Some(Drag {
                        layer: layer.clone(),
                        view,
                        plane: None,
                        scaling: true,
                        ring: vec![],
                        angle: 0.,
                        accumulated: 0.,
                        precision: if ctx.input(|i| i.modifiers.shift) {
                            0.1
                        } else {
                            1.
                        },
                        axis: 3,
                        rotate: false,
                        start: ctx.pointer_hover_pos().unwrap(),
                        current:ctx.pointer_hover_pos().unwrap(),
                        direction: egui::vec2(0.707, -0.707),
                        pixels_per_unit: 1.,
                        value: base.clone(),
                        session: session,
                        revision: revision,
                        frame,
                        time,
                    });
                    self.playing=false;
                }
            }
        }
        if interactive && self
            .authoring
            .comp_gizmo
            .drag
            .as_ref()
            .is_some_and(|d| d.view == view)
            && ctx.input(|i| i.pointer.primary_released())
        {
            if let Some(d) = self.authoring.comp_gizmo.drag.take() {
                let next = value(&d, ctx.input(|i|i.pointer.interact_pos()).unwrap_or(d.current));
                let properties = if d.scaling {
                    ["objectScaleX", "objectScaleY", "objectScaleZ"]
                } else if d.rotate {
                    ["objectRotationX", "objectRotationY", "objectRotationZ"]
                } else {
                    ["objectPositionX", "objectPositionY", "objectPositionZ"]
                };
                let values = if d.scaling {
                    next.scale
                } else if d.rotate {
                    next.rotation
                } else {
                    next.position
                };
                let original = if d.scaling {
                    d.value.scale
                } else if d.rotate {
                    d.value.rotation
                } else {
                    d.value.position
                };
                let commands: Vec<_> = (0..3)
                    .filter(|axis| {
                        d.axis == 3 || d.axis == *axis || d.plane.is_some_and(|(a, _)| a == *axis)
                    })
                    .filter(|axis| values[*axis] != original[*axis])
                    .map(|axis| {
                        editor::property(
                            &d.layer,
                            properties[axis],
                            serde_json::json!(values[axis]),
                            d.time,
                            false,
                        )
                    })
                    .collect();
                if !commands.is_empty() {
                    let known_eligible=d.view==0&&!self.authoring.views.enabled&&self.ux.maximized_panel.as_deref()==Some("Composition")
                        &&self.selected==d.layer.id&&self.selected_ids().len()==1&&eligible_known_release(doc,&d.layer,d.time);
                    self.apply(commands);
                    if known_eligible&&self.session.session_id()==d.session&&self.session.revision()==d.revision+1 {
                        self.authoring.comp_gizmo.known_release=Some(KnownGizmoRelease{
                            session:d.session,revision:self.session.revision(),frame:d.frame,time:d.time,
                            composition:doc.composition().id.clone(),layer:d.layer.id.clone(),
                        });
                    }
                }
                self.bridge_gizmo_commit(d.session,d.revision,d.frame,doc.composition().id.clone());
            }
        }
        if dragging {
            ctx.request_repaint();
        }
        busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_volume_top_side_world_gizmo_pointer_edits_graph_only_and_single_undo(){
        use aetherflow_headless::{volume_graph as vg,workflows as wf};
        let mut doc=editor::blank();let c=doc.composition_mut();c.width=640;c.height=480;
        let mut w=wf::new_workflow("volume-gizmo-probe","Volume gizmo probe");
        let mut field=wf::new_node(&w,vg::FIELD);let field_id=field.id.clone();
        let effect=field.effect.as_mut().unwrap();
        for (k,v) in [("center_z",400.),("span",65.),("aspect_x",1.2),("aspect_z",1.4),("yaw",12.)]{
            effect.params.insert(k.into(),v);
        }
        w.nodes.push(field);
        let mut renderer=wf::new_node(&w,vg::RENDER);let out=renderer.id.clone();
        renderer.inputs=vec![Some(wf::Link{node:field_id.clone(),port:"Volume".into()})];w.nodes.push(renderer);
        wf::store(&mut doc,&wf::Book{version:1,workflows:vec![w]}).unwrap();
        let(doc,owner)=vg::create(&doc,"volume-gizmo-probe",&out).unwrap();
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(doc.clone()).unwrap();
        s.show_splash=false;s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;s.authoring.views.enabled=true;
        s.alpha.tool=alpha::Tool::Select;
        let ctx=egui::Context::default();
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,800.));
        let draw=|s:&mut Studio,view:usize,events:Vec<egui::Event>|{
            s.authoring.views.full_view=Some(view);
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|{
                let doc=s.session.shared_document();s.four_views(ui,&ctx,&doc);
            });out.textures_delta.clear();
        };
        let event=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        // Pick the actual drawn world-space cage edge, not carrier rectangle.
        s.deselect_layers();draw(&mut s,3,vec![]);
        let edge=ctx.data(|d|d.get_temp::<egui::Pos2>(egui::Id::new(("volume-world-unselected-edge",&owner.layer)))).expect("actual unselected Top cage");
        draw(&mut s,3,vec![egui::Event::PointerMoved(edge),event(edge,true)]);
        draw(&mut s,3,vec![event(edge,false)]);
        assert_eq!(s.selected,owner.layer);
        let base=vg::world_transform(&doc,&owner,s.time()).unwrap();
        for (view,kind,axis) in [(3usize,0usize,0usize),(3,0,2),(2,0,1),(3,2,0),(2,2,1),(3,1,1)]{
            s.set_gizmo_mode(kind as u8);draw(&mut s,view,vec![]);
            let (p,q)=ctx.data(|d|d.get_temp::<(egui::Pos2,egui::Pos2)>(egui::Id::new(("volume-world-handle",(view+1)as u8,kind,axis)))).expect("actual projected native volume handle");
            let revision=s.session.revision();
            draw(&mut s,view,vec![egui::Event::PointerMoved(p),event(p,true)]);
            assert!(s.authoring.comp_gizmo.volume_drag.is_some(),"Top/Side native capture {view} {kind} {axis}");
            draw(&mut s,view,vec![egui::Event::PointerMoved(q)]);
            assert_eq!(s.session.revision(),revision,"draft cage itself never writes the document");
            let draft=s.authoring.comp_gizmo.volume_drag.as_ref().unwrap().draft;
            assert_ne!(draft,base);
            draw(&mut s,view,vec![event(q,false)]);
            assert_eq!(s.session.revision(),revision+1);
            let edited=s.session.document();let value=vg::world_transform(edited,&owner,s.time()).unwrap();
            let changed=match kind{0=>(value.center[axis]-base.center[axis]).abs(),2=>(value.extent[axis]-base.extent[axis]).abs(),_=>(value.rotation[axis]-base.rotation[axis]).abs()};
            assert!(changed>0.01,"native graph world value changed");
            let before=doc.composition().layers.iter().find(|l|l.id==owner.layer).unwrap();
            let after=edited.composition().layers.iter().find(|l|l.id==owner.layer).unwrap();
            let mut unchanged=after.clone();unchanged.effects=before.effects.clone();assert_eq!(&unchanged,before);
            let effect_after=after.effects[0].clone();
            let expected=draft.corners(edited,&effect_after);
            let actual=aetherflow_headless::volume::domain_corners(edited,&effect_after);
            for i in 0..8{for j in 0..3{assert!((expected[i][j]-actual[i][j]).abs()<1e-6,"painted candidate cage matches authored native volume");}}
            assert_eq!(storage::parse_project(&edited.serialize().unwrap()).unwrap(),*edited);
            s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&doc);
        }
        // Escape retires a live pointer draft without authoring.
        s.set_gizmo_mode(0);draw(&mut s,3,vec![]);
        let(p,q)=ctx.data(|d|d.get_temp::<(egui::Pos2,egui::Pos2)>(egui::Id::new(("volume-world-handle",4u8,0usize,0usize)))).unwrap();
        let rev=s.session.revision();draw(&mut s,3,vec![egui::Event::PointerMoved(p),event(p,true)]);draw(&mut s,3,vec![egui::Event::PointerMoved(q)]);
        draw(&mut s,3,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
        draw(&mut s,3,vec![event(q,false)]);assert_eq!(s.session.revision(),rev);
        let mut invalid=base;invalid.extent[0]=0.;assert!(vg::set_world_transform(&doc,&owner,s.time(),invalid).is_err());
        let mut foreign=owner.clone();foreign.layer="other".into();assert!(vg::set_world_transform(&doc,&foreign,s.time(),base).is_err());
        let mut shared=doc.clone();let mut book=wf::read(&shared).unwrap();let w=&mut book.workflows[0];
        let mut sibling=wf::new_node(w,vg::RENDER);sibling.inputs=vec![Some(wf::Link{node:field_id.clone(),port:"Volume".into()})];w.nodes.push(sibling);
        wf::store(&mut shared,&book).unwrap();assert!(vg::set_world_transform(&shared,&owner,s.time(),base).is_err());
    }

    #[test]
    fn native_locator_projected_pointer_translate_rotate_limit_and_single_undo(){
        use aetherflow_headless::{deformation::{Stack,Source,Step,Kind},geometry::{self,Geometry},primitives};
        let mut d=editor::blank();{let c=d.composition_mut();c.width=640;c.height=480;c.layers.clear();c.layer_order.clear();}
        let (mut d,seed)=primitives::add(&d,"cube").unwrap();
        let source=d.composition().layers.iter().find(|l|l.id==seed).unwrap().source.clone().unwrap();
        d.composition_mut().layers.iter_mut().find(|l|l.id==seed).unwrap().visible=false;
        let mut step=Step::new(Kind::Twist);step.id="qa-locator".into();step.input_scale=[0.2,1.,0.2];step.angle=40.;
        let (mut d,layer)=geometry::add_recipe(&d,Geometry::Deform(Stack{source:Source::Native{source:source.clone()},steps:vec![step.clone()]})).unwrap();
        let target=d.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap();let asset=target.source.clone().unwrap();
        let object=target.object_transform.as_mut().unwrap();object.position=[320.,240.,0.];object.rotation=[0.;3];object.scale=[1.;3];
        let base_transform=object.clone();
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.replace_project(d.clone());s.select_layer(&layer);s.alpha.tool=alpha::Tool::Select;
        let binding=DeformBinding{layer:layer.clone(),asset:asset.clone(),step:step.id.clone()};
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let frame=|s:&mut Studio,view:u8,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,620.))),events,..Default::default()},|ui|{
                let doc=s.session.snapshot().document;
                let _=s.projected_gizmo(ui,&ctx,&doc,egui::Pos2::ZERO,1.,ui.max_rect(),view,&|p|Some(egui::pos2(p[0]as f32,p[1]as f32)));
            });out.textures_delta.clear();out
        };
        fn find(shape:&egui::Shape,label:&str)->Option<egui::Pos2>{match shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),egui::Shape::Vec(v)=>v.iter().find_map(|v|find(v,label)),_=>None}}
        let button=|p,pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        let click=|s:&mut Studio,p:egui::Pos2|{let _=frame(s,0,vec![egui::Event::PointerMoved(p),button(p,true)]);let _=frame(s,0,vec![button(p,false)]);frame(s,0,vec![])};
        let _=frame(&mut s,0,vec![]);let out=frame(&mut s,0,vec![]);
        let menu=out.shapes.iter().find_map(|x|find(&x.shape,"Modifier locator…")).expect("visible native locator menu");
        let out=click(&mut s,menu);
        let locator=out.shapes.iter().find_map(|x|find(&x.shape,"1 · Twist locator")).expect("visible selected source modifier entry");
        let _=click(&mut s,locator);assert_eq!(s.authoring.comp_gizmo.deform_binding.as_ref(),Some(&binding));let baseline=s.session.snapshot();
        // Native projected orthographic input path; no GPU worker is needed
        // for pointer-state regression. The actual source edit, rather than
        // a fake layer transform, is committed once on release.
        let start=egui::pos2(360.,240.);let end=egui::pos2(380.,240.);
        let _=frame(&mut s,2,vec![egui::Event::PointerMoved(start),button(start,true)]);
        assert!(matches!(s.authoring.comp_gizmo.deform_drag.as_ref().map(|d|&d.handle),Some(DeformHandle::Translate{axis:0,..})));
        let _=frame(&mut s,2,vec![egui::Event::PointerMoved(end)]);assert_eq!(s.session.revision(),baseline.revision);
        assert!((s.authoring.comp_gizmo.deform_drag.as_ref().unwrap().draft.position[0]-20.).abs()<1e-5);
        let _=frame(&mut s,2,vec![button(end,false)]);assert_eq!(s.session.revision(),baseline.revision+1);
        let moved=s.session.snapshot().document;assert!((locator_source_step(&moved,&binding).unwrap().position[0]-20.).abs()<1e-5);
        assert_eq!(s.layer().unwrap().object_transform.as_ref(),Some(&base_transform));
        assert_eq!(d.assets.iter().find(|a|a.id==source),moved.assets.iter().find(|a|a.id==source));
        s.history(false);assert_eq!(s.session.snapshot().document,baseline.document);
        s.authoring.comp_gizmo.deform_binding=Some(binding.clone());s.set_gizmo_mode(1);
        // Face-on Z ring; actual pointer samples traverse increasing source
        // angle across the branch cut without flipping or changing layer pose.
        let ring_point=|degrees:f64|{let r=degrees.to_radians();egui::pos2(320.+50.*r.cos()as f32,240.-50.*r.sin()as f32)};
        let start=ring_point(150.);let end=ring_point(210.);
        let _=frame(&mut s,2,vec![egui::Event::PointerMoved(start),button(start,true)]);
        assert!(matches!(s.authoring.comp_gizmo.deform_drag.as_ref().map(|d|&d.handle),Some(DeformHandle::Rotate{axis:2,..})));
        for a in [165.,179.,190.,210.]{let _=frame(&mut s,2,vec![egui::Event::PointerMoved(ring_point(a))]);}
        assert!((s.authoring.comp_gizmo.deform_drag.as_ref().unwrap().draft.rotation[2]-60.).abs()<1.0);
        let _=frame(&mut s,2,vec![button(end,false)]);
        let rotated=s.session.snapshot().document;assert!((locator_source_step(&rotated,&binding).unwrap().rotation[2]-60.).abs()<1.0);
        assert_eq!(s.layer().unwrap().object_transform.as_ref(),Some(&base_transform));
        s.history(false);assert_eq!(s.session.snapshot().document,baseline.document);
        s.authoring.comp_gizmo.deform_binding=Some(binding.clone());s.set_gizmo_mode(0);
        let start=egui::pos2(320.,240.-step.upper as f32);let end=start+egui::vec2(0.,-16.);
        let _=frame(&mut s,2,vec![egui::Event::PointerMoved(start),button(start,true)]);
        assert!(matches!(s.authoring.comp_gizmo.deform_drag.as_ref().map(|d|&d.handle),Some(DeformHandle::Limit{lower:false,..})));
        let _=frame(&mut s,2,vec![egui::Event::PointerMoved(end)]);let _=frame(&mut s,2,vec![button(end,false)]);
        assert!((locator_source_step(&s.session.snapshot().document,&binding).unwrap().upper-step.upper-16.).abs()<1e-4);
        s.history(false);assert_eq!(s.session.snapshot().document,baseline.document);
    }


    #[test]
    #[ignore="exclusive native GPU; actual static Array X Inspector draft cadence"]
    fn native_instance_array_x_pointer_draft_presents_real_intermediate_placements(){
        use aetherflow_headless::{gpu_context,gpu_backend,mograph3d,parenting3d,primitives};
        use eframe::wgpu;
        let gpu=gpu_context::shared().unwrap();let backends=gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});
        let adapters=pollster::block_on(instance.enumerate_adapters(backends));let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        let target_format=wgpu::TextureFormat::Rgba8Unorm;let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
        let state=eframe::egui_wgpu::RenderState{instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),queue:(**gpu.queue).clone(),target_format,
            queue_submission_lock:Arc::new(std::sync::Mutex::new(())),renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY};
        let property=std::env::var("AF_INSTANCE_DRAFT_GPU_PROPERTY").unwrap_or_else(|_|"x".into());
        let mode=std::env::var("AF_INSTANCE_DRAFT_GPU_MODE").unwrap_or_else(|_|"array".into());
        let normal=std::env::var_os("AF_INSTANCE_DRAFT_GPU_NORMAL").is_some();
        let mut d=editor::blank();{let c=d.composition_mut();c.width=640;c.height=480;c.layers.clear();c.layer_order.clear();}
        let(d,raw)=primitives::add(&d,"cube").unwrap();
        let(d,target)=primitives::add(&d,"cube").unwrap();
        let (mut d,owner,normal_node)=if normal{
            use aetherflow_headless::workflows as wf;
            let mut d=d;let mut w=wf::new_workflow("instance-native-draft","Instance native draft");
            let mut source=wf::new_node(&w,"object_layer");wf::bind(&d,&mut source,&d.composition().id).unwrap();wf::bind_object_layer(&d,&mut source,Some(&raw)).unwrap();let source_id=source.id.clone();w.nodes.push(source);
            let n=wf::new_node(&w,"instance_source");let id=n.id.clone();w.nodes.push(n);
            wf::connect_in_document(&d,&mut w,&id,0,Some(wf::Link{node:source_id,port:"Geometry".into()})).unwrap();
            wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
            let b=wf::read(&d).unwrap();let owner=b.workflows[0].nodes.iter().find(|n|n.id==id).unwrap().object_layer.clone().unwrap();
            (d,owner,Some(id))
        }else{let(d,owner)=mograph3d::create(&d,&raw).unwrap();(d,owner,None)};
        aetherflow_headless::editor::feature(&mut d,aetherflow_headless::mograph::UNIFIED_INSTANCE_FEATURE);
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.object_transform.as_mut().unwrap().position=[320.,240.,0.];l.modifiers[1].values.insert("x".into(),35.);
        l.modifiers[1].kind=mode.clone();l.modifiers[1].node=match mode.as_str(){
            "grid"=>Some(aetherflow_headless::mograph::Node::Grid{rows:2}),
            "surface"=>Some(aetherflow_headless::mograph::Node::Surface{layer:target}),
            _=>None,
        };
        d.validate().unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.gpu_render_state=Some(state);s.session=Session::new(d.clone()).unwrap();if let Some(node)=normal_node.as_deref(){s.select_layer(&raw);s.open_linked_workflow("instance-native-draft",Some(node)).unwrap();assert_ne!(s.selected,owner);}
        else{s.select_layer(&owner);}
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(if normal{2200.}else{1500.},1300.));let origin=egui::pos2(if normal{1350.}else{500.},80.);
        let project=|p|aetherflow_headless::scene3d::project_point(&d,p,Time::new(0,1).unwrap()).ok().flatten().map(|q|origin+egui::vec2(q[0]as f32,q[1]as f32));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|root|{
                egui::Panel::left("instance-inspector-qa").exact_size(if normal{1200.}else{340.}).show(root,|ui|{
                    if normal{s.node_editor(ui);}else{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"array-1");}
                });
                egui::CentralPanel::default().show(root,|ui|{let doc=s.session.snapshot().document;s.projected_gizmo(ui,&ctx,&doc,origin,1.,ui.max_rect(),1,&project);});
            });out.textures_delta.clear();
        };
        draw(&mut s,vec![]);draw(&mut s,vec![]);
        let before=s.session.snapshot();
        let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("instance-numeric-draft-test","array-1",property.as_str())))).unwrap().center();
        let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
        draw(&mut s,vec![egui::Event::PointerMoved(p)]);draw(&mut s,vec![button(p,true)]);
        let started=Instant::now();let mut last=String::new();let mut values=vec![];let mut current=p;
        for i in 1..=60{let deadline=started+Duration::from_secs_f64(i as f64/60.);if let Some(wait)=deadline.checked_duration_since(Instant::now()){std::thread::sleep(wait);}
            current=p+egui::vec2(i as f32*if property.starts_with("$"){6.}else{2.},0.);draw(&mut s,vec![egui::Event::PointerMoved(current)]);
            if s.gizmo_display_texture(&d,1).is_some(){let key=s.authoring.comp_gizmo.preview_key.clone();if !key.is_empty()&&key!=last{
                let (_,_,_,_,_,_,shown_property,value):(u64,u64,i64,u8,String,String,String,f64)=serde_json::from_str(&key).unwrap();assert_eq!(shown_property,property);values.push(value);last=key;}}
            assert_eq!(s.session.revision(),before.revision,"{mode} {property} input {i}, selected {}, active {}",s.selected,s.gizmo_active());
            if normal{assert_eq!(s.authoring.nodes.workflows.active,"instance-native-draft");assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),normal_node.as_deref());}
        }
        assert!(values.len()>=3,"actual native Array draft only {} texture presentations: {}",values.len(),s.status);assert!(values.windows(2).all(|w|w[1]>=w[0]));
        let final_value=s.instance_array_draft_value(&owner,"array-1",&property).unwrap();
        let shown=s.gizmo_candidate(&s.layer().unwrap(),&ctx);let mut exact=before.document.clone();*exact.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap()=shown;
        let start=Instant::now();draw(&mut s,vec![button(current,false)]);s.reconcile_inspector_object_drag(&ctx,true);let release_ms=start.elapsed().as_secs_f64()*1000.;
        let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1);assert_eq!(after.document,exact);assert_eq!(instance_numeric_value(&after.document.composition().layers.iter().find(|l|l.id==owner).unwrap().modifiers[1],&property,Time::new(0,1).unwrap()).unwrap(),final_value);
        let before_plan=mograph3d::plan(&before.document,&owner,Time::new(0,1).unwrap(),parenting3d::IDENTITY).unwrap();let after_plan=mograph3d::plan(&after.document,&owner,Time::new(0,1).unwrap(),parenting3d::IDENTITY).unwrap();
        assert_ne!(before_plan.placements.iter().map(|p|p.world).collect::<Vec<_>>(),after_plan.placements.iter().map(|p|p.world).collect::<Vec<_>>());
        eprintln!("INSTANCE {mode} {property} actual native preview updates {} over 60 inputs, first/last {:?}/{:?}, release {:.3}ms",values.len(),values.first(),values.last(),release_ms);
    }

    #[test]
    #[ignore="native GPU coalesced locator drag with registered intermediate geometry preview textures"]
    fn native_locator_motion_presents_actual_gpu_geometry_drafts(){
        use aetherflow_headless::{deformation::{Stack,Source,Step,Kind},geometry::{self,Geometry},primitives,gpu_context,gpu_backend};
        use eframe::wgpu;
        let gpu=gpu_context::shared().unwrap();let backends=gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{backends,..wgpu::InstanceDescriptor::new_without_display_handle()});
        let adapters=pollster::block_on(instance.enumerate_adapters(backends));let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        let target_format=wgpu::TextureFormat::Rgba8Unorm;let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
        let state=eframe::egui_wgpu::RenderState{instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),queue:(**gpu.queue).clone(),target_format,
            queue_submission_lock:Arc::new(std::sync::Mutex::new(())),renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY};
        let mut d=editor::blank();{let c=d.composition_mut();c.width=320;c.height=240;c.layers.clear();c.layer_order.clear();}
        let (mut d,seed)=primitives::add(&d,"cube").unwrap();let source=d.composition().layers.iter().find(|l|l.id==seed).unwrap().source.clone().unwrap();
        d.composition_mut().layers.iter_mut().find(|l|l.id==seed).unwrap().visible=false;
        let mut step=Step::new(Kind::Twist);step.id="live-locator".into();step.input_scale=[0.2,1.,0.2];step.angle=40.;
        let (mut d,layer)=geometry::add_recipe(&d,Geometry::Deform(Stack{source:Source::Native{source},steps:vec![step.clone()]})).unwrap();
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==layer).unwrap();let asset=l.source.clone().unwrap();
        let t=l.object_transform.as_mut().unwrap();t.position=[160.,120.,0.];t.rotation=[0.;3];t.scale=[0.75;3];let object=t.clone();
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.gpu_render_state=Some(state);
        s.session=Session::new(d.clone()).unwrap();s.select_layer(&layer);s.set_gizmo_mode(0);
        let binding=DeformBinding{layer:layer.clone(),asset,step:step.id.clone()};s.authoring.comp_gizmo.deform_binding=Some(binding.clone());
        let snapshot=s.session.snapshot();let ctx=egui::Context::default();let origin=egui::pos2(80.,80.);
        let project=|p|aetherflow_headless::scene3d::project_point(&d,p,Time::new(0,1).unwrap()).ok().flatten().map(|q|origin+egui::vec2(q[0]as f32,q[1]as f32));
        let frame=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,620.))),events,..Default::default()},|ui|{
                let doc=s.session.snapshot().document;let _=s.gizmo_display_texture(&doc,1);
                let _=s.projected_gizmo(ui,&ctx,&doc,origin,1.,ui.max_rect(),1,&project);
            });out.textures_delta.clear();
        };
        let center=project(locator_object_point(step.position,&object,[1.;3])).unwrap();
        let axis=project(locator_object_point([1.,0.,0.],&object,[1.;3])).unwrap()-center;let dir=axis.normalized();
        let start=center+dir*40.;let button=|p,pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        frame(&mut s,vec![]);frame(&mut s,vec![egui::Event::PointerMoved(start),button(start,true)]);
        assert!(s.authoring.comp_gizmo.deform_drag.is_some());
        let started=Instant::now();let mut last=String::new();let mut poses=Vec::new();let mut pointer=start;
        while started.elapsed()<Duration::from_millis(1300){
            pointer+=dir*0.45;frame(&mut s,vec![egui::Event::PointerMoved(pointer)]);
            if s.gizmo_display_texture(&d,1).is_some(){
                let key=s.authoring.comp_gizmo.preview_key.clone();
                if !key.is_empty()&&key!=last{
                    let (_,_,_,_,_,_,pose):(u64,u64,i64,u8,String,String,Step)=serde_json::from_str(&key).unwrap();poses.push(pose.position[0]);last=key;
                }
            }
            assert_eq!(s.session.revision(),snapshot.revision);std::thread::sleep(Duration::from_millis(16));
        }
        assert!(poses.len()>=3,"only {} actual GPU locator-pose presentations; {}",poses.len(),s.status);assert!(poses.windows(2).all(|p|p[0]<=p[1]+1e-8));
        pointer=start+(pointer-start)*0.55;frame(&mut s,vec![egui::Event::PointerMoved(pointer)]);
        let desired=s.authoring.comp_gizmo.deform_drag.as_ref().unwrap().draft.clone();let waiting=Instant::now();
        loop{frame(&mut s,vec![]);if s.gizmo_display_texture(&d,1).is_some(){
            if let Ok((_,_,_,_,_,_,pose))=serde_json::from_str::<(u64,u64,i64,u8,String,String,Step)>(&s.authoring.comp_gizmo.preview_key){if pose==desired{break;}}
        }assert!(waiting.elapsed()<Duration::from_secs(15),"held locator draft did not reach display: {}",s.status);std::thread::sleep(Duration::from_millis(10));}
        frame(&mut s,vec![button(pointer,false)]);assert_eq!(s.session.revision(),snapshot.revision+1);
        assert_eq!(locator_source_step(&s.session.snapshot().document,&binding),Some(&desired));assert_eq!(s.layer().unwrap().object_transform.as_ref(),Some(&object));
        s.history(false);assert_eq!(s.session.snapshot().document,d);
    }

    #[test]
    fn projected_axis_drag_commits_one_edit_and_undo_restores_pose() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let id = s.layer().unwrap().id;
        let doc = aetherflow_headless::scene3d::toggle(
            &s.session.snapshot().document,
            std::slice::from_ref(&id),
            true,
        )
        .unwrap();
        s.replace_project(doc);
        let before = s.session.snapshot();
        let layer = s.layer().unwrap();
        let base = evaluate::object_transform(&layer, s.time())
            .unwrap()
            .unwrap();
        let drag = Drag {
            layer: layer.clone(),
            view: 0,
            plane: None,
            scaling: false,
            ring: vec![],
            angle: 0.,
            accumulated: 0.,
            precision: 1.,
            axis: 0,
            rotate: false,
            start: egui::pos2(200., 200.),
            current:egui::pos2(200.,200.),
            direction: Vec2::X,
            pixels_per_unit: 2.,
            value: base.clone(),
            session: before.session_id,
            revision: before.revision,
            frame: s.frame,
            time: s.time(),
        };
        assert_eq!(
            value(&drag, egui::pos2(240., 200.)).position[0],
            base.position[0] + 20.
        );
        s.authoring.comp_gizmo.drag = Some(drag);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 700.),
                )),
                events: vec![
                    egui::Event::PointerMoved(egui::pos2(240., 200.)),
                    egui::Event::PointerButton {
                        pos: egui::pos2(240., 200.),
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Default::default(),
                    },
                ],
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    s.composition_gizmo(
                        ui,
                        &ctx,
                        &before.document,
                        egui::pos2(0., 0.),
                        1.,
                        ui.max_rect(),
                    );
                });
            },
        );
        output.textures_delta.clear();
        assert_eq!(s.session.revision(), before.revision + 1);
        assert_eq!(
            evaluate::object_transform(&s.layer().unwrap(), s.time())
                .unwrap()
                .unwrap()
                .position[0],
            base.position[0] + 20.
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
    }

    #[test]
    fn invalidating_drag_preview_cancels_inflight_generation() {
        let mut state = State {
            pending_key: Some("old-frame".into()),
            preview_key: "old-frame".into(),
            ..State::default()
        };
        let before = state.preview_generation.load(AtomicOrdering::Acquire);
        state.invalidate_preview();
        assert_ne!(
            state.preview_generation.load(AtomicOrdering::Acquire),
            before
        );
        assert!(state.pending_key.is_none());
        assert!(state.preview_key.is_empty());
    }

    #[test]
    #[ignore = "requires native GPU; verifies the composition gizmo preview stays resident"]
    fn native_drag_preview_uses_gpu_viewport_and_display_without_cpu_pixel_paths() {
        let mut doc = editor::blank();
        doc.composition_mut().width = 64;
        doc.composition_mut().height = 48;
        doc.validate().unwrap();
        render::reset_cpu_pixel_path_counters();

        let display = render_drag_preview_gpu(&doc, 0, 2, &|| false).unwrap();
        assert_eq!((display.width(), display.height()), (32, 24));
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default(),
            "drag preview must not render a CPU image or pack RGBA8 pixels"
        );
    }
}

fn segment_distance(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let v = b - a;
    (p - (a + v * ((p - a).dot(v) / v.length_sq().max(1e-12)).clamp(0., 1.))).length()
}
fn try_normalize(value: Vec2) -> Option<Vec2> {
    let length = value.length();
    (length.is_finite() && length > 1e-5).then(|| value / length)
}
pub(super) fn mode_for_key(key: egui::Key) -> Option<u8> {
    match key {
        egui::Key::Q => Some(3),
        egui::Key::W => Some(0),
        egui::Key::E => Some(1),
        egui::Key::R => Some(2),
        _ => None,
    }
}
fn draw_axis_arrow(
    painter: &egui::Painter,
    center: egui::Pos2,
    direction: Vec2,
    tip: egui::Pos2,
    color: Color32,
    width: f32,
) {
    let base = center + direction * 10.;
    let head_base = tip - direction * 10.;
    let perpendicular = egui::vec2(-direction.y, direction.x);
    painter.line_segment([base, head_base], egui::Stroke::new(width, color));
    painter.add(egui::Shape::convex_polygon(
        vec![
            tip,
            head_base + perpendicular * 5.5,
            head_base - perpendicular * 5.5,
        ],
        color,
        egui::Stroke::new(1., Color32::from_white_alpha(150)),
    ));
}
fn ring_angle(ring:&[egui::Pos2],p:egui::Pos2)->f64{
    ring_angle_near(ring,p,None)
}
fn ring_angle_near(ring:&[egui::Pos2],p:egui::Pos2,previous:Option<f64>)->f64{
    if ring.is_empty(){return 0.;}
    let samples=|i:usize|{
        let a=ring[i];let b=ring[(i+1)%ring.len()];
        let v=b-a;
        let t=((p-a).dot(v)/v.length_sq().max(1e-12)).clamp(0.,1.);
        (p.distance(a+v*t),(i as f64+t as f64)*std::f64::consts::TAU/ring.len()as f64)
    };
    let nearest=(0..ring.len()).map(samples).min_by(|a,b|a.0.total_cmp(&b.0)).unwrap();
    let Some(previous)=previous else{return nearest.1;};
    // A foreshortened ring's two arcs can project within subpixels. Keep
    // the captured angular branch when candidates are visually coincident
    // rather than swapping to the opposite arc as pointer noise changes.
    let angular_distance=|a:f64,b:f64|((a-b+std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)-std::f64::consts::PI).abs();
    // Do not introduce dead-band or drag lag along the same visible arc.
    // Only a distinct competing branch can override the exact closest point.
    if angular_distance(nearest.1,previous)<=std::f64::consts::FRAC_PI_6{return nearest.1;}
    (0..ring.len()).map(samples)
        .filter(|(distance,angle)|*distance<=nearest.0+1.25
            && angular_distance(*angle,nearest.1)>std::f64::consts::FRAC_PI_6
            && angular_distance(*angle,previous)<angular_distance(nearest.1,previous))
        .min_by(|a,b|a.0.total_cmp(&b.0)
            .then_with(||angular_distance(a.1,previous).total_cmp(&angular_distance(b.1,previous))))
        .unwrap_or(nearest).1
}

#[cfg(test)]
mod gesture_tests {
    use super::*;
    fn run(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>, view: u8) {
        let d = s.session.snapshot().document;
        let pivot =
            aetherflow_headless::scene3d::selection_geometry(&d, &s.layer().unwrap(), s.time())
                .unwrap()
                .2;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(800., 600.))),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    s.projected_gizmo(
                        ui,
                        ctx,
                        &d,
                        egui::Pos2::ZERO,
                        1.,
                        ui.max_rect(),
                        view,
                        &|p| {
                            Some(egui::pos2(
                                300. + (p[0] - pivot[0]) as f32,
                                250. + (p[1] - pivot[1]) as f32,
                            ))
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
    }
    fn event(p: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }
    fn setup() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let id = s.layer().unwrap().id;
        let doc = aetherflow_headless::scene3d::toggle(&s.session.snapshot().document, &[id], true)
            .unwrap();
        s.replace_project(doc);
        s
    }
    #[test]
    fn anchored_object_drag_keeps_one_candidate_and_stable_bounds_across_pointer_samples(){
        // Use real projected gizmo pointer events, offset and scaled display,
        // rather than constructing a Drag manually.
        let mut s=setup();
        let ctx=egui::Context::default();
        let before=s.session.snapshot();
        let layer=s.layer().unwrap();
        let pivot=aetherflow_headless::scene3d::selection_geometry(&before.document,&layer,s.time()).unwrap().2;
        let project=|p:[f64;3]|Some(egui::pos2(
            260.+(p[0]-pivot[0])as f32*1.5,
            190.+(p[1]-pivot[1])as f32*1.5));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let doc=s.session.snapshot().document;
            let mut out=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,600.))),
                events,..Default::default()
            },|root|{egui::CentralPanel::default().show(root,|ui|{
                s.projected_gizmo(ui,&ctx,&doc,egui::pos2(35.,27.),1.5,ui.max_rect(),2,&project);
            });});
            out.textures_delta.clear();out.shapes
        };
        draw(&mut s,vec![]);draw(&mut s,vec![]);
        let start=egui::pos2(310.,190.);
        draw(&mut s,vec![egui::Event::PointerMoved(start),event(start,true)]);
        let capture=s.authoring.comp_gizmo.drag.as_ref().unwrap();
        assert_eq!(capture.axis,0);
        assert!(capture.plane.is_none());
        let serial=s.authoring.comp_gizmo.serial;
        let generation=s.authoring.comp_gizmo.preview_generation.load(AtomicOrdering::Acquire);
        let base=evaluate::object_transform(&layer,s.time()).unwrap().unwrap();
        let mut last=None;
        for dx in [12.,24.,36.,36.]{
            let p=start+egui::vec2(dx,0.);
            let painted=draw(&mut s,vec![egui::Event::PointerMoved(p)]);
            let candidate=s.gizmo_candidate(&layer,&ctx);
            let actual=candidate.object_transform.unwrap();
            assert!((actual.position[0]-base.position[0]-dx as f64/1.5).abs()<1e-6);
            assert_eq!(actual.position[1..],base.position[1..]);
            let shown=s.gizmo_candidate(&layer,&ctx);
            let (vertices,edges,_)=aetherflow_headless::scene3d::selection_geometry(&before.document,&shown,s.time()).unwrap();
            for [a,b] in edges{
                let pair=[project(vertices[a]).unwrap(),project(vertices[b]).unwrap()];
                assert!(painted.iter().any(|clip|matches!(&clip.shape,egui::Shape::LineSegment{points,stroke}
                    if stroke.color==Color32::LIGHT_BLUE&&*points==pair)),"candidate cage edge missing");
            }
            assert!(s.authoring.comp_gizmo.result_belongs_to_gesture(serial,generation));
            assert!(s.session.current(&before));
            last=Some(actual);
        }
        // A repeated frame with no motion never returns to the press pose.
        draw(&mut s,vec![]);
        assert_eq!(s.gizmo_candidate(&layer,&ctx).object_transform,last);
        draw(&mut s,vec![event(start+egui::vec2(36.,0.),false)]);
        assert_eq!(s.session.revision(),before.revision+1);
        assert_eq!(evaluate::object_transform(&s.layer().unwrap(),s.time()).unwrap(),last);
        assert!(!s.authoring.comp_gizmo.result_belongs_to_gesture(serial,generation));
        s.history(false);assert_eq!(s.session.snapshot().document,before.document);
    }

    #[test]
    #[ignore="native GPU; real coalesced object gesture workers and egui numeric/viewport pointer events"]
    fn native_object_drag_and_inspector_scrub_present_intermediate_gpu_poses(){
        use aetherflow_headless::{gpu_context,gpu_backend,document::ObjectTransform};
        use eframe::wgpu;
        let gpu=gpu_context::shared().unwrap();
        let backends=gpu_backend::selected_backends().unwrap();
        let instance=wgpu::Instance::new(wgpu::InstanceDescriptor{
            backends,..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters=pollster::block_on(instance.enumerate_adapters(backends));
        let adapter=adapters.iter().find(|a|a.get_info()==gpu.adapter_info).unwrap().clone();
        let target_format=wgpu::TextureFormat::Rgba8Unorm;
        let renderer=eframe::egui_wgpu::Renderer::new(&gpu.device,target_format,Default::default());
        let state=eframe::egui_wgpu::RenderState{
            instance,adapter,available_adapters:adapters,device:(*gpu.device).clone(),
            queue:(**gpu.queue).clone(),target_format,
            queue_submission_lock:Arc::new(std::sync::Mutex::new(())),
            renderer:Arc::new(egui::epaint::mutex::RwLock::new(renderer)),
            surface_config:eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY,
        };
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.gpu_render_state=Some(state);
        let fixture=std::env::var_os("AF_OBJECT_MOTION_DENSE_FIXTURE");
        let closed_fixture=std::env::var_os("AF_CLOSED_RELIEF_FIXTURE");
        let (doc,id)=if let Some(path)=closed_fixture.as_ref(){
            let d=storage::open(std::path::Path::new(path)).unwrap();
            let id=d.composition().layers.iter().find(|l|aetherflow_headless::lighting::surface(&d,&l.id)
                .is_some_and(|s|s.maps.displacement_direction==aetherflow_headless::lighting::DisplacementDirection::ClosedSurfaceNormal)).unwrap().id.clone();
            (d,id)
        }else if let Some(path)=fixture.as_ref(){
            let mut d=storage::open(std::path::Path::new(path)).unwrap();
            d.active_composition=d.compositions.iter().find(|c|c.name.starts_with("02 ")).map(|c|c.id.clone());
            let id=d.composition().layers.iter().find(|l|l.name.contains("armchair")).unwrap().id.clone();
            (d,id)
        }else{
            let mut d=editor::blank();d.composition_mut().width=640;d.composition_mut().height=360;
            aetherflow_headless::primitives::add(&d,"cube").unwrap()
        };
        s.session=Session::new(doc.clone()).unwrap();s.select_layer(&id);s.set_gizmo_mode(0);
        if std::env::var_os("AF_LAYOUT_UI_MOTION").is_some(){s.set_viewport_layout(true);assert!(s.viewport_layout_for_document(s.session.document()));}
        let lod=std::env::var_os("AF_LAYOUT_UI_LOD").is_some();
        if lod{assert!(s.viewport_layout);s.viewport_layout_lod=true;s.profiler.start();}
        if closed_fixture.is_some(){s.profiler.start();}
        let ctx=egui::Context::default();
        let scale=0.75;let origin=egui::pos2(80.,100.);
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1500.,1700.))),
                events,..Default::default()
            },|root|{
                egui::Panel::right("object-scrub-native").default_size(430.).resizable(false).show(root,|ui|s.object_controls(ui));
                egui::CentralPanel::default().show(root,|ui|{
                    let doc=s.session.snapshot().document;
                    // The production viewer first selects its display image.
                    // This retires a release bridge after Undo, before the
                    // Inspector field has crossed its drag threshold.
                    let _display=s.gizmo_display_texture(&doc,1);
                    let time=s.time();
                    s.projected_gizmo(ui,&ctx,&doc,origin,scale,ui.max_rect(),1,&|p|{
                        aetherflow_headless::scene3d::project_point(&doc,p,time).ok().flatten()
                        .map(|q|origin+egui::vec2(q[0]as f32,q[1]as f32)*scale)
                    });
                });
            });
            out.textures_delta.clear();
        };
        let completed_pose=|s:&Studio|{
            let key=&s.authoring.comp_gizmo.preview_key;
            if key.is_empty()||!s.gizmo_active(){None}else{
                let (session,revision,frame,view,pose): (u64,u64,i64,u8,ObjectTransform)=serde_json::from_str(key).unwrap();
                assert_eq!((session,revision,frame,view),(s.session.session_id(),s.session.revision(),s.frame,1));
                Some(pose)
            }
        };
        for mode in ["viewport","Position","Rotation"]{
            draw(&mut s,vec![]);draw(&mut s,vec![]);
            assert!(s.authoring.comp_gizmo.preview_key.is_empty(),"prior gesture release/Undo must retire the previous display before a new capture");
            let before=s.session.snapshot();
            let prior_lod=if lod{s.profiler.capture.lod_faces_for_test()}else{0};
            let prior_relief=s.profiler.capture.closed_motion_faces_for_revision_test(before.revision);
            let base=evaluate::object_transform(&s.layer().unwrap(),s.time()).unwrap().unwrap();
            let (mut pointer,direction)=if mode=="viewport"{
                let pivot=aetherflow_headless::scene3d::selection_geometry(&before.document,&s.layer().unwrap(),s.time()).unwrap().2;
                let project=|p|aetherflow_headless::scene3d::project_point(&before.document,p,s.time()).unwrap().map(|q|origin+egui::vec2(q[0]as f32,q[1]as f32)*scale).unwrap();
                let center=project(pivot);let delta=(project([pivot[0]+16.,pivot[1],pivot[2]])-center).normalized();
                (center+delta*48.,delta)
            }else{
                let rect=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("object-transform-field",mode,0usize)))).unwrap();
                (rect.center(),egui::Vec2::X)
            };
            draw(&mut s,vec![egui::Event::PointerMoved(pointer),event(pointer,true)]);
            let original=pointer;
            let interval=Duration::from_millis(16);
            let started=Instant::now();
            let mut keys=Vec::<String>::new();
            let mut commits=Vec::<f64>::new();
            let expected_divisor=preview::AdaptiveStage::Proxy.viewport_divisor(
                preview::divisor(s.ux.prefs.preview_divisor),s.viewport_layout_for_document(s.session.document()));
            let expected_size=[before.document.composition().width.div_ceil(expected_divisor),
                before.document.composition().height.div_ceil(expected_divisor)];
            let mut poses=Vec::<ObjectTransform>::new();
            let mut last=String::new();
            let mut count=0u32;
            while started.elapsed()<Duration::from_millis(if fixture.is_some(){2200}else{1300}){
                pointer+=direction*0.9;
                draw(&mut s,vec![egui::Event::PointerMoved(pointer)]);
                if let Some(pose)=completed_pose(&s){
                    assert!(s.gizmo_display_texture(&before.document,1).is_some());
                    let key=s.authoring.comp_gizmo.preview_key.clone();
                    if key!=last{
                        let output=&s.authoring.comp_gizmo.preview.as_ref().unwrap().output;
                        assert_eq!([output.width(),output.height()],expected_size);
                        commits.push(started.elapsed().as_secs_f64()*1000.);
                        last=key.clone();keys.push(key);poses.push(pose);
                    }
                }
                assert_eq!(s.session.revision(),before.revision,"motion must remain a draft");
                count+=1;
                if let Some(delay)=(started+interval.mul_f64(count as f64)).checked_duration_since(Instant::now()){
                    std::thread::sleep(delay);
                }
            }
            assert!(poses.len()>=3,"{mode} only {} actual GPU texture commits while moving",poses.len());
            if lod{assert!(s.profiler.capture.lod_faces_for_test()>prior_lod,
                "{mode} native draft must use actual reduced geometry while eligible");}
            if closed_fixture.is_some(){assert!(s.profiler.capture.closed_motion_faces_for_revision_test(before.revision)>prior_relief,
                "{mode} native draft must actually build closed-relief proxy geometry");}
            let channel=|p:&ObjectTransform|if mode=="Rotation"{p.rotation[0]}else{p.position[0]};
            assert!(poses.windows(2).all(|w|channel(&w[0])<=channel(&w[1])+1e-6),"{mode} forward pose went backward");
            let forward=s.gizmo_candidate(&s.layer().unwrap(),&ctx).object_transform.unwrap();
            assert!(channel(&forward)>channel(&base));
            // Reverse direction without release and park until latest draft
            // reaches the actual registered texture.
            pointer=original+direction*((pointer-original).length()*0.6);
            draw(&mut s,vec![egui::Event::PointerMoved(pointer)]);
            let desired=s.gizmo_candidate(&s.layer().unwrap(),&ctx).object_transform.unwrap();
            assert!(channel(&desired)<channel(&forward));
            let wait=Instant::now();
            loop{
                draw(&mut s,vec![]);
                if completed_pose(&s).is_some_and(|p|p==desired){break;}
                assert!(wait.elapsed()<Duration::from_secs(20),"{mode} parked draft never completed: {}",s.status);
                std::thread::sleep(Duration::from_millis(8));
            }
            draw(&mut s,vec![event(pointer,false)]);
            assert_eq!(s.session.revision(),before.revision+1);
            assert_eq!(evaluate::object_transform(&s.layer().unwrap(),s.time()).unwrap().unwrap(),desired);
            assert!(!s.gizmo_active());
            // One native Undo operation restores the exact authored document.
            s.history(false);assert_eq!(s.session.snapshot().document,before.document);
            let mut gaps=commits.windows(2).map(|w|w[1]-w[0]).collect::<Vec<_>>();
            gaps.sort_by(f64::total_cmp);let n=gaps.len();
            eprintln!("{mode}: {} actual registered GPU pose textures in {} input samples, divisor={expected_divisor}, commit interval p50={:.2}ms p95={:.2}ms, reverse + latest parked + one Undo.",
                poses.len(),count,(gaps[(n-1)/2]+gaps[n/2])*0.5,gaps[(n*95).div_ceil(100)-1]);
        }
        s.release_all_native_previews();
    }

    #[test]
    fn mesh_rotation_ring_winding_matches_native_geometry_from_both_camera_sides(){
        use egui::epaint::ColorMode;
        let colors=[Color32::from_rgb(235,62,62),Color32::from_rgb(66,205,105),Color32::from_rgb(76,145,255)];
        let face_indices=[[1,2,5,6],[2,3,6,7],[4,5,6,7]];
        let time=Time::new(0,1).unwrap();
        for perspective in [false,true]{
            for back in [false,true]{
                for axis in 0..3{
                    let mut d=editor::blank();d.composition_mut().width=640;d.composition_mut().height=360;
                    let (mut d,id)=aetherflow_headless::primitives::add(&d,"cube").unwrap();
                    let l=d.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
                    assert!(l.spatial_coordinates);
                    l.object_transform.as_mut().unwrap().rotation=if perspective{[15.,25.,7.]}else{[0.;3]};
                    let pivot=aetherflow_headless::scene3d::selection_geometry(&d,d.composition().layers.iter().find(|l|l.id==id).unwrap(),time).unwrap().2;
                    if perspective{
                        let (mut next,camera)=aetherflow_headless::scene3d::add_camera(&d).unwrap();
                        let camera=next.composition_mut().layers.iter_mut().find(|l|l.id==camera).unwrap();
                        let (x,y):(f64,f64)=if back{(152.,-36.)}else{(28.,36.)};
                        let (sx,cx)=x.to_radians().sin_cos();let (sy,cy)=y.to_radians().sin_cos();
                        let t=camera.object_transform.as_mut().unwrap();
                        t.rotation=[x,y,0.];t.position=[pivot[0]+960.*sy*cx,pivot[1]-960.*sx,pivot[2]+960.*cy*cx];
                        d=next;
                    }
                    d.validate().unwrap();
                    let project=|point:[f64;3]|{
                        if perspective{
                            aetherflow_headless::scene3d::project_point(&d,point,time).ok().flatten()
                                .map(|q|egui::pos2(400.+(q[0]-320.)as f32,300.+(q[1]-180.)as f32))
                        }else{
                            let (a,b)=match axis{0=>(2,1),1=>(0,2),_=>(0,1)};
                            Some(egui::pos2(400.+(point[a]-pivot[a])as f32*if back{-1.}else{1.},
                                300.+(point[b]-pivot[b])as f32))
                        }
                    };
                    let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
                    let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
                    s.session=Session::new(d.clone()).unwrap();s.select_layer(&id);s.set_gizmo_mode(1);
                    let ctx=egui::Context::default();
                    let draw=|s:&mut Studio,events:Vec<egui::Event>|{
                        let mut out=ctx.run_ui(egui::RawInput{
                            screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,700.))),
                            events,..Default::default()},|root|{
                                egui::CentralPanel::default().show(root,|ui|{
                                    let current=s.session.snapshot().document;
                                    s.projected_gizmo(ui,&ctx,&current,egui::Pos2::ZERO,1.,ui.max_rect(),2,&project);
                                });
                            });
                        out.textures_delta.clear();out.shapes
                    };
                    draw(&mut s,vec![]);let painted=draw(&mut s,vec![]);
                    let rings:Vec<Vec<egui::Pos2>>=colors.iter().map(|color|{
                        painted.iter().find_map(|shape|match &shape.shape{
                            egui::Shape::Path(path) if path.points.len()==129&&path.stroke.color==ColorMode::Solid(*color)=>Some(path.points.clone()),
                            _=>None
                        }).expect("real painted axis ring")
                    }).collect();
                    let ring=&rings[axis];
                    let layer=s.layer().unwrap();
                    let base=evaluate::object_transform(&layer,time).unwrap().unwrap();
                    let center=project(pivot).unwrap();
                    // Independent native geometry oracle: the positive face
                    // normal in the Euler plane traces the painted ring's
                    // direction when this native rotation component increases.
                    // Earlier Euler rotations are identity for the probe;
                    // the later authored components remain exactly unchanged.
                    for index in [0,16,32,48,64,80,96,112]{
                        let mut probe=layer.clone();
                        let r=probe.object_transform.as_mut().unwrap();
                        for a in 0..axis{r.rotation[a]=0.;}
                        r.rotation[axis]=index as f64*360./128.;
                        let (vertices,_,p)=aetherflow_headless::scene3d::selection_geometry(&d,&probe,time).unwrap();
                        let face=face_indices[(axis+1)%3];
                        let point=std::array::from_fn(|i|face.iter().map(|&v|vertices[v][i]).sum::<f64>()/4.);
                        let physical=project(point).unwrap()-project(p).unwrap();
                        let marker=ring[index]-center;
                        assert!(physical.normalized().dot(marker.normalized())>0.999,
                            "real geometry and ring winding differ: perspective={perspective},back={back},axis={axis},sample={index},mesh vector={physical:?},ring vector={marker:?}");
                    }
                    let start_index=(0..128).max_by(|&i,&j|{
                        let separation=|i:usize|rings.iter().enumerate().filter(|(a,_)|*a!=axis)
                            .flat_map(|(_,r)|r.windows(2)).map(|w|segment_distance(ring[i],w[0],w[1]))
                            .fold(f32::INFINITY,f32::min);
                        separation(i).total_cmp(&separation(j))
                    }).unwrap();
                    let start=ring[start_index];
                    let before=s.session.snapshot();
                    draw(&mut s,vec![egui::Event::PointerMoved(start),event(start,true)]);
                    assert_eq!(s.authoring.comp_gizmo.drag.as_ref().unwrap().axis,axis);
                    // 450° forward crosses the branch cut, then 180°
                    // reverse crosses it again while preserving one capture.
                    for step in (1..=40).chain((24..40).rev()){
                        let index=(start_index+step*4)%128;
                        let point=ring[index];
                        let painted=draw(&mut s,vec![egui::Event::PointerMoved(point)]);
                        let shown=s.gizmo_candidate(&layer,&ctx);
                        let angle=shown.object_transform.as_ref().unwrap().rotation[axis]-base.rotation[axis];
                        assert!((angle-step as f64*11.25).abs()<0.3,
                            "axis {axis}, back {back}, perspective {perspective}, step {step}: {angle}");
                        let (vertices,edges,_)=aetherflow_headless::scene3d::selection_geometry(&d,&shown,time).unwrap();
                        for [a,b] in edges{
                            let pair=[project(vertices[a]).unwrap(),project(vertices[b]).unwrap()];
                            assert!(painted.iter().any(|shape|matches!(&shape.shape,egui::Shape::LineSegment{points,stroke}
                                if stroke.color==Color32::LIGHT_BLUE&&*points==pair)),"painted cage disagrees with native draft");
                        }
                        assert!(s.session.current(&before));
                    }
                    let end=ring[(start_index+24*4)%128];
                    draw(&mut s,vec![event(end,false)]);
                    let committed=evaluate::object_transform(&s.layer().unwrap(),time).unwrap().unwrap();
                    assert!((committed.rotation[axis]-base.rotation[axis]-270.).abs()<0.3);
                    for other in (0..3).filter(|&a|a!=axis){assert_eq!(committed.rotation[other],base.rotation[other]);}
                    assert_eq!(s.session.revision(),before.revision+1);
                    s.history(false);assert_eq!(s.session.snapshot().document,before.document);
                }
            }
        }
    }
    #[test]
    fn foreshortened_rotation_arc_does_not_switch_branch_on_overlapping_pointer_samples(){
        let ring:Vec<_>=(0..128).map(|i|{
            let a=i as f32*std::f32::consts::TAU/128.;
            egui::pos2(a.cos()*0.20,a.sin()*52.)
        }).collect();
        let mut previous=ring_angle(&ring,ring[8]);
        for i in (9..=25).chain((9..25).rev()){
            // Bias pointer toward the nearly coincident opposite arc.
            let point=egui::pos2(-ring[i].x,ring[i].y);
            let next=ring_angle_near(&ring,point,Some(previous));
            assert!((next-i as f64*std::f64::consts::TAU/128.).abs()<0.08,
                "foreshortened ring switched to opposite branch at {i}: {next}");
            previous=next;
        }
    }

    #[test]
    fn qwer_map_to_universal_translate_rotate_scale() {
        assert_eq!(mode_for_key(egui::Key::Q), Some(3));
        assert_eq!(mode_for_key(egui::Key::W), Some(0));
        assert_eq!(mode_for_key(egui::Key::E), Some(1));
        assert_eq!(mode_for_key(egui::Key::R), Some(2));
        assert_eq!(mode_for_key(egui::Key::A), None);
        let mut studio = setup();
        for (key, expected) in [
            (egui::Key::Q, (true, false, false)),
            (egui::Key::W, (false, false, false)),
            (egui::Key::E, (false, true, false)),
            (egui::Key::R, (false, false, true)),
        ] {
            studio.set_gizmo_mode(mode_for_key(key).unwrap());
            assert_eq!(
                (
                    studio.authoring.comp_gizmo.combined,
                    studio.authoring.comp_gizmo.rotate,
                    studio.authoring.comp_gizmo.scale,
                ),
                expected
            );
        }
    }
    #[test]
    fn scale_handle_and_uniform_center_commit_once_in_all_ortho_surfaces() {
        for view in [2, 3, 4] {
            for uniform in [false, true] {
                let mut s = setup();
                s.authoring.comp_gizmo.scale = true;
                let ctx = egui::Context::default();
                let before = s.session.snapshot();
                let base = evaluate::object_transform(&s.layer().unwrap(), s.time())
                    .unwrap()
                    .unwrap();
                let start = if uniform {
                    egui::pos2(300., 250.)
                } else {
                    egui::pos2(360., 250.)
                };
                let end = start + egui::vec2(30., 0.);
                run(
                    &mut s,
                    &ctx,
                    vec![egui::Event::PointerMoved(start), event(start, true)],
                    view,
                );
                assert!(s.gizmo_active());
                run(&mut s, &ctx, vec![egui::Event::PointerMoved(end)], view);
                assert_eq!(s.session.revision(), before.revision);
                run(&mut s, &ctx, vec![event(end, false)], view);
                let next = evaluate::object_transform(&s.layer().unwrap(), s.time())
                    .unwrap()
                    .unwrap();
                assert!(next.scale[0] > base.scale[0]);
                assert_eq!(next.position, base.position);
                if uniform {
                    assert_eq!(next.scale[0] / base.scale[0], next.scale[1] / base.scale[1]);
                } else {
                    assert_eq!(next.scale[1], base.scale[1]);
                }
                assert_eq!(s.session.revision(), before.revision + 1);
                s.session.undo(s.session.revision()).unwrap();
                assert_eq!(s.session.snapshot().document, before.document);
            }
        }
    }
    #[test]
    fn projected_ring_selects_axis_and_escape_cancels() {
        let mut s = setup();
        s.authoring.comp_gizmo.rotate = true;
        let ctx = egui::Context::default();
        let before = s.session.snapshot();
        let start = egui::pos2(300. + 52. * 0.70710677, 250. + 52. * 0.70710677);
        let end = egui::pos2(300. - 52. * 0.70710677, 250. + 52. * 0.70710677);
        run(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(start), event(start, true)],
            2,
        );
        assert!(s.gizmo_active());
        assert_eq!(s.authoring.comp_gizmo.drag.as_ref().unwrap().axis, 2);
        run(&mut s, &ctx, vec![egui::Event::PointerMoved(end)], 2);
        run(&mut s, &ctx, vec![event(end, false)], 2);
        let next = evaluate::object_transform(&s.layer().unwrap(), s.time())
            .unwrap()
            .unwrap();
        let old = evaluate::object_transform(
            before
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == s.selected)
                .unwrap(),
            s.time(),
        )
        .unwrap()
        .unwrap();
        assert!((next.rotation[2] - old.rotation[2] - 90.).abs() < 0.2);
        s.session.undo(s.session.revision()).unwrap();
        run(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(start), event(start, true)],
            2,
        );
        run(
            &mut s,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            2,
        );
        assert!(!s.gizmo_active());
        assert_eq!(s.session.snapshot().document, before.document);
    }
}

#[cfg(test)]
mod spherical_field_tests{
    use super::*;
    use aetherflow_headless::{mograph::{self,Field,Node,Source},modifiers::Modifier,mograph3d,parenting3d as mat};
    fn fixture(spatial:bool)->(Studio,String){
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.alpha.tool=alpha::Tool::Select;
        // Real event/guide tests, never spawn native GPU draft work.
        s.gpu_device_lost=Some("offscreen CPU-only field gesture test".into());
        let(mut d,owner)=if spatial{let(doc,cube)=aetherflow_headless::starter::default_cube().unwrap();mograph3d::create(&doc,&cube).unwrap()}
          else{let mut d=editor::blank();let owner=mograph::create(&mut d,Source::Layer("solid-blue".into())).unwrap();(d,owner)};
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
        let mut move_=Modifier::new("transform","field-consumer".into());move_.field_id=Some("field-sphere".into());move_.values.insert("x".into(),20.);
        let mut f=Modifier::new("field","field-sphere".into());f.node=Some(Node::Field(Field::Spherical));
        f.values.insert("x".into(),if spatial{100.}else{260.});f.values.insert("y".into(),if spatial{0.}else{180.});f.values.insert("extent".into(),80.);
        if spatial{let o=l.object_transform.as_mut().unwrap();o.position=[-20.,10.,0.];o.rotation=[8.,12.,15.];o.scale=[1.05,0.95,1.1];}
        else{l.position=[130.,110.];f.tracks.push(Track{property:"x".into(),interpolation:"linear".into(),keys:vec![Key{time:Time::new(0,1).unwrap(),value:serde_json::json!(260.),tangents:None},Key{time:Time::new(1,1).unwrap(),value:serde_json::json!(300.),tangents:None}]});}
        l.modifiers.extend([move_,f]);d.validate().unwrap();
        s.apply(vec![Command::ReplaceDocument{document:d}]);assert!(s.open_mograph_controller(&owner));(s,owner)
    }
    fn button(p:egui::Pos2,pressed:bool)->egui::Event{egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}}
    fn select_actual_field_node(s:&mut Studio,ctx:&egui::Context){
        let run=|s:&mut Studio,events:Vec<egui::Event>|{let mut origin=egui::Pos2::ZERO;
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1250.,700.))),events,..Default::default()},|ui|{
                let l=s.layer().unwrap();let area=ui.available_rect_before_wrap();origin=area.min;s.mograph_graph_canvas(ui,&l,area);
            });origin
        };
        let before=s.session.snapshot();let p=run(s,vec![])+egui::vec2(265.,233.);
        run(s,vec![egui::Event::PointerMoved(p),button(p,true)]);run(s,vec![button(p,false)]);
        assert_eq!(s.authoring.nodes.workflows.mograph_graph.selected_modifier(),Some("field-sphere"));
        assert_eq!(s.session.revision(),before.revision);assert_eq!(s.session.snapshot().document,before.document);
        assert!(s.selected_spherical_field(s.session.document()).is_some_and(|(_,_,v)|v));
    }
    fn values(s:&Studio)->FieldValues{let l=s.layer().unwrap();let m=l.modifiers.iter().find(|m|m.id=="field-sphere").unwrap();FieldValues::read(m,s.time()).unwrap()}
    #[test]
    fn field_2d_native_graph_selection_center_radius_single_undo_and_escape(){
        let(mut s,owner)=fixture(false);let ctx=egui::Context::default();select_actual_field_node(&mut s,&ctx);
        let view=egui::Context::default();let clip=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,650.));
        let origin=egui::pos2(20.,30.);let scale=1.5;
        let run=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut busy=false;let out=view.run_ui(egui::RawInput{screen_rect:Some(clip),events,..Default::default()},|ui|{
                let d=s.session.shared_document();
                // Deliberately wrong 3D camera projection; the real 2D field
                // must ignore it and use composition world coordinates.
                busy=s.projected_gizmo(ui,&view,&d,origin,scale,clip,0,&|_|Some(egui::pos2(5.,5.)));
            });(busy,out.shapes.len())
        };
        let p=origin+egui::vec2(260.,180.)*scale;let target=p+egui::vec2(45.,-30.);
        let before=s.session.snapshot();assert!(run(&mut s,vec![egui::Event::PointerMoved(p)]).0);
        assert!(run(&mut s,vec![button(p,true)]).0);assert!(s.gizmo_active());
        run(&mut s,vec![egui::Event::PointerMoved(target)]);assert_eq!(s.session.revision(),before.revision);assert_eq!(s.authoring.comp_gizmo.field_drag.as_ref().unwrap().draft.center,[290.,160.,0.]);
        run(&mut s,vec![button(target,false)]);assert_eq!(s.session.revision(),before.revision+1);assert!(!s.gizmo_active());
        assert_eq!(values(&s).center,[290.,160.,0.]);
        let l=s.layer().unwrap();let f=l.modifiers.iter().find(|m|m.id=="field-sphere").unwrap();
        assert_eq!(f.tracks[0].keys[0].value,serde_json::json!(290.));assert_eq!(f.tracks[0].keys[1].value,serde_json::json!(300.));
        let consumer=l.modifiers.iter().find(|m|m.id=="field-consumer").unwrap();
        assert_eq!(mograph::weight(&l,consumer,s.time(),[290.,160.]).unwrap(),1.);
        assert!((mograph::weight(&l,consumer,s.time(),[330.,160.]).unwrap()-0.5).abs()<1e-9);
        // Actual selected field radius handle on positive projected x axis.
        let current=origin+egui::vec2(290.,160.)*scale;let r=current+egui::vec2(80.*scale,0.);let end=r+egui::vec2(30.,0.);
        let rev=s.session.revision();assert!(run(&mut s,vec![egui::Event::PointerMoved(r),button(r,true)]).0);
        run(&mut s,vec![egui::Event::PointerMoved(end)]);assert_eq!(s.session.revision(),rev);
        run(&mut s,vec![button(end,false)]);assert_eq!(s.session.revision(),rev+1);assert!((values(&s).extent-100.).abs()<1e-6);
        let after=s.session.snapshot();s.session.undo(s.session.revision()).unwrap();assert_eq!(values(&s).extent,80.);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
        // Native Escape cancels a transient center move; no history.
        let rev=s.session.revision();run(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);
        run(&mut s,vec![egui::Event::PointerMoved(target)]);assert!(s.gizmo_active());
        run(&mut s,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:Some(egui::Key::Escape),pressed:true,repeat:false,modifiers:Default::default()}]);
        run(&mut s,vec![button(target,false)]);assert_eq!(s.session.revision(),rev);assert!(!s.gizmo_active());
        assert_eq!(s.selected,owner);assert_ne!(before.document,after.document);
    }
    #[test]
    fn field_3d_projection_matches_renderer_placement_space_orbit_and_undo(){
        let(mut s,owner)=fixture(true);let ctx=egui::Context::default();select_actual_field_node(&mut s,&ctx);
        let before=s.session.snapshot();let time=s.time();let local=values(&s).center;
        let group=mograph3d::field_space(&before.document,&owner,time).unwrap();
        let batch=mograph3d::plan(&before.document,&owner,time,mat::IDENTITY).unwrap();
        assert_eq!(batch.placements[0].world,group,"exact native first-placement matrix");
        let expected=mat::point(group,local);
        let mut nav=aetherflow_headless::editor_camera::Navigation::frame(&before.document,time,None);nav.orbit(18.,-12.);
        let orbit=aetherflow_headless::editor_camera::preview_document(&before.document,&nav).unwrap();
        let camera=|p|aetherflow_headless::scene3d::project_point(&orbit,p,time).ok().flatten().map(|p|egui::pos2(p[0]as f32*0.5,p[1]as f32*0.5));
        let center=camera(expected).expect("visible actual editor orbit field center");
        let view=egui::Context::default();let clip=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,700.));
        assert!(clip.contains(center));
        let run=|s:&mut Studio,events:Vec<egui::Event>|{let mut busy=false;
            let _=view.run_ui(egui::RawInput{screen_rect:Some(clip),events,..Default::default()},|ui|{
                let mut d=s.session.snapshot().document;d=aetherflow_headless::editor_camera::preview_document(&d,&nav).unwrap();
                busy=s.projected_gizmo(ui,&view,&d,egui::Pos2::ZERO,0.5,clip,1,&camera);
            });busy
        };
        assert!(run(&mut s,vec![egui::Event::PointerMoved(center)]));assert!(run(&mut s,vec![button(center,true)]));
        let target=center+egui::vec2(5.,-4.);run(&mut s,vec![egui::Event::PointerMoved(target)]);
        assert_eq!(s.session.revision(),before.revision);
        run(&mut s,vec![button(target,false)]);assert_eq!(s.session.revision(),before.revision+1);
        let after=s.session.snapshot();let local_after=values(&s).center;assert_ne!(local_after,local);
        let projected=camera(mat::point(group,local_after)).unwrap();assert!(projected.distance(target)<0.6,"projected {projected:?} target {target:?}");
        let new_batch=mograph3d::plan(&after.document,&owner,time,mat::IDENTITY).unwrap();
        assert!(new_batch.placements.iter().zip(&batch.placements).any(|(a,b)|a.world!=b.world),"native field drag changes evaluated placements");
        assert_eq!(mograph3d::field_space(&after.document,&owner,time).unwrap(),group);
        let l=s.layer().unwrap();assert_eq!(l.object_transform,before.document.composition().layers.iter().find(|l|l.id==owner).unwrap().object_transform);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
    }
    #[test]
    fn disabled_disconnected_or_stale_spherical_selection_never_captures(){
        let(mut s,owner)=fixture(false);let ctx=egui::Context::default();select_actual_field_node(&mut s,&ctx);
        let view=egui::Context::default();let p=egui::pos2(260.,180.);let clip=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,600.));
        let run=|s:&mut Studio,events:Vec<egui::Event>|{let mut busy=false;let _=view.run_ui(egui::RawInput{screen_rect:Some(clip),events,..Default::default()},|ui|{
            let d=s.session.shared_document();busy=s.projected_gizmo(ui,&view,&d,egui::Pos2::ZERO,1.,clip,0,&|q|Some(egui::pos2(q[0]as f32,q[1]as f32)));
        });busy};
        let mut d=s.session.snapshot().document;let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers.iter_mut().find(|m|m.id=="field-sphere").unwrap().enabled=false;
        s.apply(vec![Command::ReplaceDocument{document:d}]);assert!(!run(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]));assert!(!s.gizmo_active());run(&mut s,vec![button(p,false)]);
        let mut d=s.session.snapshot().document;let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers.iter_mut().find(|m|m.id=="field-sphere").unwrap().enabled=true;l.modifiers.iter_mut().find(|m|m.id=="field-consumer").unwrap().field_id=None;
        s.apply(vec![Command::ReplaceDocument{document:d}]);assert!(!run(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]));assert!(!s.gizmo_active());run(&mut s,vec![button(p,false)]);
        s.select_layer("solid-blue");assert!(s.selected_spherical_field(s.session.document()).is_none());
    }
    #[test]
    fn linear_and_noise_truthful_native_field_handles_edit_extent_and_orientation(){
        use aetherflow_headless::mograph::{Field,Node};
        for kind in [Field::Linear,Field::Noise]{
            let(mut s,owner)=fixture(false);
            let mut d=s.session.snapshot().document;
            let f=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers.iter_mut().find(|m|m.id=="field-sphere").unwrap();
            f.node=Some(Node::Field(kind));s.apply(vec![Command::ReplaceDocument{document:d}]);
            let ctx=egui::Context::default();select_actual_field_node(&mut s,&ctx);
            let view=egui::Context::default();let clip=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,650.));
            let run=|s:&mut Studio,events:Vec<egui::Event>|{
                let mut busy=false;
                let _=view.run_ui(egui::RawInput{screen_rect:Some(clip),events,..Default::default()},|ui|{
                    let d=s.session.shared_document();busy=s.projected_gizmo(ui,&view,&d,egui::Pos2::ZERO,1.,clip,0,&|q|Some(egui::pos2(q[0]as f32,q[1]as f32)));
                });busy
            };
            let start=egui::pos2(340.,180.);let end=egui::pos2(360.,180.);
            let before=s.session.snapshot();assert!(run(&mut s,vec![egui::Event::PointerMoved(start)]));
            assert!(run(&mut s,vec![button(start,true)]));run(&mut s,vec![egui::Event::PointerMoved(end)]);assert_eq!(s.session.revision(),before.revision);
            run(&mut s,vec![button(end,false)]);assert_eq!(s.session.revision(),before.revision+1);assert!((values(&s).extent-100.).abs()<1e-6);
            s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&before.document);
            if kind==Field::Linear{
                let pivot=egui::pos2(260.,232.);let dest=pivot+egui::vec2(-9.,0.);
                assert!(run(&mut s,vec![egui::Event::PointerMoved(pivot)]));assert!(run(&mut s,vec![button(pivot,true)]));
                run(&mut s,vec![egui::Event::PointerMoved(dest)]);run(&mut s,vec![button(dest,false)]);
                assert!((values(&s).rotation-10.).abs()<0.2);s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&before.document);
            }
        }
    }
    #[test]
    fn normal_workflow_field_selection_reuses_native_viewport_controller(){
        let(mut s,owner)=fixture(false);s.open_mograph_workflow_template(&owner);
        let b=aetherflow_headless::workflows::read(s.session.document()).unwrap();
        let active=s.authoring.nodes.workflows.active.clone();
        let n=b.workflows.iter().find(|w|w.id==active).unwrap().nodes[0].id.clone();
        s.authoring.nodes.workflows.selected=Some(n.clone());
        s.select_normal_workflow_field(&active,&n,&owner,"field-sphere");
        assert_eq!(s.normal_workflow_field(),Some((owner.as_str(),"field-sphere")));
        assert!(s.selected_spherical_field(s.session.document()).is_some_and(|(_,_,active)|active));
        assert!(!s.smart_viewer_is_node());
        s.authoring.nodes.workflows.selected=None;
        assert!(s.normal_workflow_field().is_none());
    }

    #[test]
    fn actual_follow_focus_connected_field_visible_on_held_cold_exact_preview_and_owner_reselection(){
        for spatial in [false,true]{
            let(mut s,owner)=fixture(spatial);
            let mut doc=s.session.snapshot().document;
            let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
            let m=l.modifiers.iter_mut().find(|m|m.id=="field-consumer").unwrap();
            m.kind="randomize".into();m.node=Some(Node::Randomize);
            l.modifiers[0].instance_chain=Some(mograph::InstanceChain::legacy(&l.modifiers).unwrap());
            editor::feature(&mut doc,mograph::INSTANCE_CHAIN_FEATURE);
            doc.validate().unwrap();
            s.apply(vec![Command::ReplaceDocument{document:doc}]);
            assert!(s.open_mograph_controller(&owner));
            s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Auto;
            s.alpha.item_view=false;s.authoring.views.enabled=false;s.ux.prefs.show_layer_bounds=false;
            let graph=egui::Context::default();graph.all_styles_mut(|style|style.animation_time=0.);
            let graph_draw=|s:&mut Studio,events:Vec<egui::Event>|{
                let _=graph.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1400.,760.))),events,..Default::default()},|ui|s.node_editor(ui));
            };
            graph_draw(&mut s,vec![]);
            let header=graph.data(|d|d.get_temp::<Rect>(egui::Id::new(("native-mograph-header-test","modifier:field-sphere")))).unwrap().center();
            let click=|s:&mut Studio|{graph_draw(s,vec![egui::Event::PointerMoved(header),button(header,true)]);graph_draw(s,vec![button(header,false)]);};
            // User clicks another Timeline source then the graph field again.
            let source=match mograph::source(&s.layer().unwrap()).unwrap(){Source::Layer(id)|Source::Mesh(id)=>id.clone(),_=>panic!()};
            s.select_layer(&source);s.ux.selected_panel="Timeline".into();s.alpha.tool=alpha::Tool::Hand;
            let before=s.session.snapshot();click(&mut s);
            assert_eq!(s.selected,owner);assert!(s.alpha.tool==alpha::Tool::Select);
            assert_eq!(s.authoring.nodes.workflows.mograph_graph.selected_modifier(),Some("field-sphere"));
            assert!(s.selected_spherical_field(s.session.document()).is_some_and(|(_,_,active)|active));
            assert!(!s.smart_viewer_is_node());
            let view=egui::Context::default();view.all_styles_mut(|style|style.animation_time=0.);
            let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,850.));
            let draw=|s:&mut Studio,events:Vec<egui::Event>|{
                view.data_mut(|d|d.remove::<egui::Pos2>(egui::Id::new(("native-field-center-test",0u8))));
                let snapshot=s.session.snapshot();
                let output=view.run_ui(egui::RawInput{screen_rect:Some(screen),events,..Default::default()},|ui|s.composition_contents(ui,&view,&snapshot.document));
                let center=view.data(|d|d.get_temp::<egui::Pos2>(egui::Id::new(("native-field-center-test",0u8))));
                fn field_label(shape:&egui::Shape)->usize{match shape{
                    egui::Shape::Text(t) if t.galley.text().starts_with("Spherical Field")=>1,
                    egui::Shape::Vec(v)=>v.iter().map(field_label).sum(),_=>0}}
                let labels:usize=output.shapes.iter().map(|s|field_label(&s.shape)).sum();
                (center,labels)
            };
            // No texture: real Composition Viewer paints a truthful held guide.
            s.texture=None;s.shown=None;let cold=draw(&mut s,vec![]);assert_eq!(cold.1,1);
            let install=|s:&mut Studio,frame:i64|{
                let snap=s.session.snapshot();s.shown=Some((snap.session_id,snap.revision,frame));s.preview_composition=Some(snap.document.composition().id.clone());
                s.texture=Some(view.load_texture("native field viewer diagnostic equivalent display texture",egui::ColorImage::filled([4,4],Color32::WHITE),Default::default()));
            };
            s.frame=0;install(&mut s,0);let _=draw(&mut s,vec![]);let exact=draw(&mut s,vec![]);
            assert_eq!(exact.1,1);let p=exact.0.expect("visible selected spherical field on exact preview");
            assert!(screen.contains(p));
            s.ux.selected_panel="Timeline".into();let focused=draw(&mut s,vec![]);assert_eq!(focused.1,1);assert!(focused.0.unwrap().distance(p)<0.1);
            s.ux.selected_panel="Node Editor".into();s.frame=1;let pending=draw(&mut s,vec![]);assert_eq!(pending.1,1);
            let held=pending.0.unwrap();assert!(held.distance(p)<0.1,"held overlay matches displayed time");
            draw(&mut s,vec![egui::Event::PointerMoved(held),button(held,true)]);
            assert!(!s.gizmo_active(),"held guide is paint-only");
            draw(&mut s,vec![button(held,false)]);assert_eq!(s.session.document(),&before.document);
            // Connecting a field changes the revision before its new
            // image arrives: show current authored guide, but no stale hit.
            s.frame=0;install(&mut s,0);
            s.shown=Some((s.session.session_id(),s.session.revision().saturating_sub(1),0));
            let old=draw(&mut s,vec![]);assert_eq!(old.1,1);let old_center=old.0.unwrap();
            draw(&mut s,vec![egui::Event::PointerMoved(old_center),button(old_center,true)]);
            assert!(!s.gizmo_active());
            draw(&mut s,vec![button(old_center,false)]);
            s.frame=0;install(&mut s,0);let picked=draw(&mut s,vec![]).0.unwrap();
            draw(&mut s,vec![egui::Event::PointerMoved(picked),button(picked,true)]);
            assert!(s.gizmo_active(),"fresh real viewer captures native field handle");
            let end=picked+egui::vec2(10.,-7.);
            draw(&mut s,vec![egui::Event::PointerMoved(end)]);
            assert_eq!(s.session.revision(),before.revision);
            draw(&mut s,vec![button(end,false)]);
            assert_eq!(s.session.revision(),before.revision+1);
            let edited=s.session.snapshot().document;
            assert_ne!(edited,before.document);
            edited.validate().unwrap();
            assert_eq!(serde_json::from_slice::<Document>(&serde_json::to_vec(&edited).unwrap()).unwrap(),edited);
            s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&before.document);
        }
    }

}
