use super::*;
use std::collections::{BTreeMap, VecDeque};
#[path = "approved_delivery.rs"]
mod delivery;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct QueuedRender {
    #[serde(default = "queue_enabled")]
    pub enabled: bool,
    pub document: Document,
    pub revision: u64,
    pub path: PathBuf,
    pub first: i64,
    pub last: i64,
    pub movie: bool,
    #[serde(default)]
    pub codec: movie::Codec,
    #[serde(default = "queue_enabled")]
    pub keep_sequence: bool,
    #[serde(default)]
    pub conform_originals: bool,
    #[serde(skip)]
    pub(super) delivery: Option<Arc<delivery::Locked>>,
}
struct FinalStage(PathBuf);
impl Drop for FinalStage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn final_stage(destination: &std::path::Path) -> Result<FinalStage, String> {
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or("Final output needs an existing destination folder")?;
    let stage = parent.join(format!(".afs-final-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&stage).map_err(|e| e.to_string())?;
    Ok(FinalStage(stage))
}

fn queue_enabled() -> bool {
    true
}
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RenderDefaults {
    #[serde(default)]
    pub color_profile: aetherflow_headless::color_finishing::OutputProfile,
    #[serde(default)]
    pub image_format: export::ImageFormat,
    pub folder: PathBuf,
    pub movie: bool,
    pub codec: movie::Codec,
    pub keep_sequence: bool,
}
impl Default for RenderDefaults {
    fn default() -> Self {
        Self {
            folder: std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("Desktop"),
            image_format: export::ImageFormat::Png8,
            color_profile: Default::default(),
            movie: true,
            codec: movie::Codec::Prores4444,
            keep_sequence: false,
        }
    }
}
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OutputPreset {
    #[serde(default)]
    color_profile: aetherflow_headless::color_finishing::OutputProfile,
    codec: Option<movie::Codec>,
    image_format: export::ImageFormat,
    keep_sequence: bool,
}
impl OutputPreset {
    fn from_job(item: &QueuedRender) -> Self {
        Self {
            codec: item.movie.then_some(item.codec),
            color_profile: aetherflow_headless::color_finishing::output(&item.document),
            image_format: export::image_format(&item.document),
            keep_sequence: item.movie && item.keep_sequence,
        }
    }

    fn apply(self, item: &mut QueuedRender) {
        item.movie = self.codec.is_some();
        if let Some(codec) = self.codec {
            item.codec = codec;
        }
        item.keep_sequence = self.keep_sequence;
        export::set_image_format(&mut item.document, self.image_format);
        let _=aetherflow_headless::color_finishing::set_output(&mut item.document,self.color_profile);
    }

    fn label(self) -> &'static str {
        self.codec
            .map_or(self.image_format.label(), movie::Codec::label)
    }
}
type ItemKey = (String, i64, u64, u64, String);
type ItemResult = (
    ItemKey,
    Result<std::sync::Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>,
);
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum ProjectSort {
    #[default]
    Name,
    Kind,
    Size,
    Duration,
}
#[derive(Default)]
pub struct Alpha {
    pub panel_positions: std::collections::BTreeMap<String, egui::Pos2>,
    pub panel_sizes: std::collections::BTreeMap<String, Vec2>,
    pub panel_drag: Option<(String, egui::Pos2, egui::Pos2, Vec2, bool)>,
    pub tool: Tool,
    pub last_path_tool: Option<Tool>,
    pub last_shape_icon: Option<icons::Icon>,
    /// The explicit Shape dropdown creates a source even on a selected layer;
    /// the legacy rectangle/ellipse mask tools and Q shortcut retain their route.
    pub shape_draw_item: bool,
    pub project_search: String,
    pub project_filter: String,
    pub project_folder_filter: String,
    pub project_folder_targets: Vec<(String, Rect, egui::LayerId)>,
    pub project_canvas_drop: Option<(String, egui::Pos2)>,
    pub item_canvas_drop: Option<(String, egui::Pos2)>,
    pub project_sort: ProjectSort,
    pub project_sort_reverse: bool,
    pub pan: Vec2,
    pub gesture: Option<(egui::Pos2, egui::Pos2)>,
    pub float_project: bool,
    pub float_inspector: bool,
    pub float_timeline: bool,
    pub item_view: bool,
    pub item_window: bool,
    pub item_frame: i64,
    item_transport_source: Option<(u64, String)>,
    item_play_next: Option<std::time::Instant>,
    item_playback_view: Option<(Rect, egui::LayerId)>,
    item_playback_space: bool,
    item_marks: BTreeMap<String, ItemMarks>,
    item_video_clock: Option<ItemVideoClock>,
    item_marks_session: Option<u64>,
    pub item_layer: Option<(String, String)>,
    pub item_navigation: super::view_navigation::Navigation,
    item_orbit: ItemOrbit,
    item_channel:aetherflow_headless::gpu_display::DisplayChannel,
    pub item_key: Option<ItemKey>,
    pub item_pending: Option<mpsc::Receiver<ItemResult>>,
    pub item_pending_key: Option<ItemKey>,
    pub item_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub item_error: Option<String>,
    pub item_texture: Option<egui::TextureId>,
    pub queue: VecDeque<QueuedRender>,
    pub queue_open: bool,
    pub queue_running: bool,
    pub output_preset_name: String,
    delivery: delivery::State,
    pub render_history: Vec<(PathBuf, String)>,
}
#[derive(Clone, Copy, Debug, Default)]
struct ItemMarks {
    first: Option<i64>,
    last: Option<i64>,
    fps: Option<Time>,
}

impl ItemMarks {
    fn mark_in(&mut self, frame: i64) {
        self.first = Some(frame);
        self.last = self.last.map(|last| last.max(frame));
    }

    fn mark_out(&mut self, frame: i64) {
        self.last = Some(frame);
        self.first = self.first.map(|first| first.min(frame));
    }

    fn range(self, last: i64) -> (i64, i64) {
        let first = self.first.unwrap_or(0).clamp(0, last);
        (first, self.last.unwrap_or(last).clamp(first, last))
    }
}

fn viewer_transport_next(frame: i64, last: i64, ready: bool) -> Option<i64> {
    (ready && frame < last).then(|| frame + 1)
}

#[derive(Clone, Copy)]
pub(super) struct ViewerTransportRange {
    pub first: i64,
    pub last: i64,
    pub source_origin: Time,
}

impl ViewerTransportRange {
    pub(super) fn for_layer(comp: &aetherflow_headless::document::Composition, layer: &Layer) -> Option<Self> {
        let frame_count = evaluate::frame_count(comp).ok()?;
        let fps = comp.fps.seconds();
        let to_frame = |time: Time| {
            let n = i128::from(time.num) * i128::from(comp.fps.num);
            let d = i128::from(time.den) * i128::from(comp.fps.den);
            i64::try_from(-(-n).div_euclid(d)).ok()
        };
        let (first, end, source_origin) = if let Some(timing) = &layer.timing {
            (to_frame(timing.in_point)?.max(0), to_frame(timing.out_point)?.min(frame_count), timing.start)
        } else {
            (0, frame_count, Time::new(0, 1).ok()?)
        };
        (fps.is_finite() && fps > 0. && end > first).then_some(Self {first, last: end - 1, source_origin})
    }
    fn source_mark(self, viewer_frame: i64, viewer_rate: Time, mark_rate: Time) -> i64 {
        ((viewer_frame as f64 / viewer_rate.seconds() - self.source_origin.seconds())
            * mark_rate.seconds() + 1e-9).floor().max(0.) as i64
    }
    fn viewer_mark(self, source_frame: i64, viewer_rate: Time, mark_rate: Time) -> i64 {
        (((source_frame as f64 / mark_rate.seconds() + self.source_origin.seconds())
            * viewer_rate.seconds() - 1e-9).ceil() as i64).clamp(self.first, self.last)
    }
}

struct ItemVideoClock {
    path: String,
    rate: Option<Time>,
    pending: Option<mpsc::Receiver<Option<Time>>>,
}

fn probe_item_frame_rate(path: String) -> Option<Time> {
    let metadata = aetherflow_headless::media::run_helper(&["probe".into(), path]).ok()?;
    let metadata: serde_json::Value = serde_json::from_slice(&metadata).ok()?;
    let fps = metadata["fps"]
        .as_f64()
        .filter(|rate| (1. ..=240.).contains(rate))?;
    for numerator in [24_000, 30_000, 60_000, 120_000] {
        if (fps - numerator as f64 / 1001.).abs() < 0.0001 {
            return Time::new(numerator, 1001).ok();
        }
    }
    Time::new((fps * 1000.).round() as i64, 1000).ok()
}

const ITEM_DEFAULT_FPS: Time = Time { num: 24, den: 1 };

fn item_sample(frame: i64, rate: Time) -> aetherflow_headless::Result<Time> {
    Time::wide(
        i128::from(frame) * i128::from(rate.den),
        i128::from(rate.num),
    )
}

fn item_source_clock(
    asset: Option<&aetherflow_headless::document::ProjectItem>,
    composition: Option<&aetherflow_headless::document::Composition>,
) -> Option<(Time, Time)> {
    if let Some(comp) = composition {
        return Some((comp.fps, comp.duration));
    }
    let duration = asset?.duration?;
    let duration = Time::new((duration * 1_000_000.).round() as i64, 1_000_000).ok()?;
    (duration.num > 0).then_some((Time { num: 24, den: 1 }, duration))
}

fn item_last_frame(fps: Time, duration: Time) -> i64 {
    let numerator = i128::from(duration.num) * i128::from(fps.num);
    let denominator = i128::from(duration.den) * i128::from(fps.den);
    ((numerator + denominator - 1) / denominator - 1).max(0) as i64
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Text,
    RotoBrush,
    Pen,
    Points,
    Tangent,
    Hand,
    Zoom,
    Rectangle,
    Ellipse,
    Orbit,
}

fn item_channel_tools(ui:&mut egui::Ui,channel:&mut aetherflow_headless::gpu_display::DisplayChannel){
    use aetherflow_headless::gpu_display::DisplayChannel::*;
    egui::ComboBox::from_id_salt("item-display-channel").selected_text(channel.label()).width(48.).show_ui(ui,|ui|{
        for c in [Rgb,Red,Green,Blue,Alpha]{ui.selectable_value(channel,c,c.label());}
    }).response.on_hover_text("Display only · inspect straight color or alpha coverage");
}

/// Independent view state. No camera or mesh command is sent to Session.
#[derive(Clone,Copy,Debug,PartialEq)]
pub(super) struct ItemOrbit { pub(super) yaw:f64,pitch:f64,dolly:f64,light_angle:f64,light_intensity:f64,light_color:[f64;3],pub(super) shaded:bool,pub(super) wireframe:bool,drag:Option<(egui::Pos2,egui::PointerButton)> }
impl Default for ItemOrbit {fn default()->Self{Self{yaw:25.,pitch:15.,dolly:1.,light_angle:330.,light_intensity:1.7,light_color:[1.;3],shaded:true,wireframe:false,drag:None}}}
impl ItemOrbit {
    pub(super) fn reset_camera(&mut self){let (shaded,wireframe,light_angle,light_intensity,light_color)=(self.shaded,self.wireframe,self.light_angle,self.light_intensity,self.light_color);*self=Self{shaded,wireframe,light_angle,light_intensity,light_color,..Self::default()};}
    fn reset_light(&mut self){let defaults=Self::default();self.light_angle=defaults.light_angle;self.light_intensity=defaults.light_intensity;self.light_color=defaults.light_color;}
    fn inspection_light(self)->aetherflow_headless::lighting::Light{
        aetherflow_headless::lighting::Light{direction:self.light_direction(),ambient:0.3,intensity:self.light_intensity,color:self.light_color,..Default::default()}
    }
    #[cfg(test)]
    pub(super) fn with_test_light(mut self,angle:f64)->Self{self.light_angle=angle;self}
    pub(super) fn key(self)->String{format!("|orbit:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{}:{}",self.yaw.to_bits(),self.pitch.to_bits(),self.dolly.to_bits(),self.light_angle.to_bits(),self.light_intensity.to_bits(),self.light_color[0].to_bits(),self.light_color[1].to_bits(),self.light_color[2].to_bits(),self.shaded,self.wireframe)}
    fn light_direction(self)->[f64;3]{
        // Fixed 35-degree elevation; azimuth is world-space, independent of
        // the editor camera's yaw, pitch or distance.
        let angle=icons::wrapped_degrees(self.light_angle).to_radians();
        let (sin,cos)=angle.sin_cos();
        let (up,horizontal)=35_f64.to_radians().sin_cos();
        [sin*horizontal,-up,cos*horizontal]
    }
    pub(super) fn light_control(&mut self,ui:&mut egui::Ui){
        let (rect,icon)=ui.allocate_exact_size(egui::vec2(18.,21.),egui::Sense::click());
        icons::paint(ui,rect,icons::Icon::InspectionLight,Color32::from_gray(178));
        icon.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Label,true,"Reset inspection light"));
        if icon.clicked(){self.reset_light();ui.ctx().request_repaint();}
        icon.on_hover_text("Inspection light · click to reset angle, intensity and tint");
        let mut angle=self.light_angle;
        let response=ui.add(icons::Number::new(&mut angle).wrap_degrees().speed(1.).suffix("°").fixed_width(56.));
        if response.hovered(){
            let delta=ui.input_mut(|input|{let delta=input.smooth_scroll_delta.y;input.smooth_scroll_delta.y=0.;delta});
            angle=icons::wrapped_degrees(angle+f64::from(delta)*0.25);
        }
        if angle.is_finite()&&angle!=self.light_angle {
            self.light_angle=icons::wrapped_degrees(angle);
            ui.ctx().request_repaint();
        }
        #[cfg(test)]
        ui.data_mut(|data|data.insert_temp(egui::Id::new("item-inspection-light-angle-rect"),response.rect));
        response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::DragValue,true,format!("Inspection light angle: {:.1}°",angle)));
        response.on_hover_text("Inspection light angle · drag, type, or scroll");
        let mut intensity=self.light_intensity;
        let response=ui.add(icons::Number::new(&mut intensity).range(0. ..=100.).speed(0.01).fixed_width(48.));
        if intensity.is_finite()&&intensity!=self.light_intensity{self.light_intensity=intensity.clamp(0.,100.);ui.ctx().request_repaint();}
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("item-inspection-light-intensity-rect"),response.rect));
        response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::DragValue,true,format!("Inspection light intensity: {:.2}",self.light_intensity)));
        response.on_hover_text("Inspection light intensity · direct key light, 0–100 · preview only");
        let mut rgb=self.light_color.map(|v|v as f32);
        let response=ui.color_edit_button_rgb(&mut rgb);
        if response.changed()&&rgb.iter().all(|v|v.is_finite()){self.light_color=rgb.map(|v|f64::from(v.clamp(0.,1.)));ui.ctx().request_repaint();}
        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("item-inspection-light-color-rect"),response.rect));
        response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,"Inspection light color"));
        response.on_hover_text("Inspection light color · preview only");
    }
    pub(super) fn dragging(&self)->bool{self.drag.is_some()}
    pub(super) fn interact(&mut self,ui:&egui::Ui,viewport:Rect)->bool{
        let old=(self.yaw,self.pitch,self.dolly);
        let ctx=ui.ctx();
        if ctx.pointer_hover_pos().is_some_and(|p|viewport.contains(p)&&ctx.layer_id_at(p)==Some(ui.layer_id())){
            let delta=ctx.input_mut(|i|{let d=i.smooth_scroll_delta.y;i.smooth_scroll_delta=Vec2::ZERO;d});
            self.dolly=(self.dolly*(-f64::from(delta)*0.003).exp()).clamp(0.35,5.);
        }
        for e in ctx.input(|i|i.events.clone()) { match e {
            egui::Event::PointerButton{pos,button,pressed:true,..} if viewport.contains(pos)&&ctx.layer_id_at(pos)==Some(ui.layer_id())&&matches!(button,egui::PointerButton::Primary|egui::PointerButton::Secondary)=>self.drag=Some((pos,button)),
            egui::Event::PointerMoved(p)=>if let Some((prior,button))=self.drag{let d=p-prior;self.yaw=(self.yaw-f64::from(d.x)*0.3).rem_euclid(360.);self.pitch=(self.pitch+f64::from(d.y)*0.3).clamp(-89.,89.);self.drag=Some((p,button));},
            egui::Event::PointerButton{button,pressed:false,..} if self.drag.is_some_and(|(_,b)|b==button)=>self.drag=None,
            egui::Event::WindowFocused(false)=>self.drag=None,
            _=>(),
        }}
        if self.drag.is_some_and(|(_,button)|!ctx.input(|i|i.pointer.button_down(button))){self.drag=None;}
        if self.drag.is_some(){ctx.set_cursor_icon(egui::CursorIcon::Grabbing);}
        old!=(self.yaw,self.pitch,self.dolly)
    }
}

/// Prefer a valid, authored native instance of this Project source. Its
/// scene pixels, graph binding, source geometry and displacement scale remain
/// exactly as authored; all other objects/lights are hidden in a disposable clone.
fn item_mesh_scene(doc:&Document,id:&str,orbit:ItemOrbit)->Result<(Document,Time),String>{
    use aetherflow_headless::{editor_camera,lighting,scene3d};
    let matching=|c:&aetherflow_headless::document::Composition|c.layers.iter().find(|l|l.source.as_deref()==Some(id)&&l.scene_3d&&l.object_transform.is_some()).map(|l|l.id.clone());
    let selected=(!aetherflow_headless::glb_import::has_assembly(doc,id)).then(||matching(doc.composition()).map(|l|(doc.composition().id.clone(),l)).or_else(||doc.compositions.iter().find_map(|c|matching(c).map(|l|(c.id.clone(),l))))).flatten();
    let(mut d,selected)=if let Some((comp,layer))=selected{let mut d=doc.clone();d.active_composition=Some(comp);(d,vec![layer])}else{
        let (mut d,cid)=editor::composition_from_item(doc,id).map_err(|e|e.to_string())?;
        d.active_composition=Some(cid);
        let ids=d.composition().layers.iter().filter(|l|l.source.as_deref()==Some(id)||l.scene_3d).map(|l|l.id.clone()).collect::<Vec<_>>();
        d=scene3d::toggle(&d,&ids,true).map_err(|e|e.to_string())?;
        (d,ids)
    };
    if selected.is_empty(){return Err("Mesh inspector has no native instance".into());}
    let ids=selected.into_iter().collect::<std::collections::BTreeSet<_>>();
    let time=d.composition().layers.iter().find(|l|ids.contains(&l.id)).and_then(|l|l.timing.as_ref()).map(|t|t.in_point).unwrap_or(Time{num:0,den:1});
    inspection_mesh_scene(&d,&d.composition().id,&ids,orbit,time)
}

/// Shared native inspection scene. The explicit layer identities retain the
/// authored per-instance material and geometry; the clone is never committed.
pub(super) struct PreparedMeshInspection {
    pub(super) document:Document,
    navigation:aetherflow_headless::editor_camera::Navigation,
    time:Time,
}
impl PreparedMeshInspection{
    pub(super) fn adopt_reference_navigation(&mut self,reference:&Self){self.navigation=reference.navigation.clone();}
    pub(super) fn scene(&self,orbit:ItemOrbit)->Result<(Document,Time),String>{
        self.scene_with_reference(orbit,self)
    }
    // During an actual modeling gesture, hold the accepted inspection
    // framing fixed instead of refitting the changing geometry each sample.
    pub(super) fn scene_with_reference(&self,orbit:ItemOrbit,reference:&Self)->Result<(Document,Time),String>{
        use aetherflow_headless::{editor_camera,lighting};
        let mut nav=reference.navigation.clone();
        nav.yaw=orbit.yaw;nav.pitch=orbit.pitch;nav.distance=(nav.distance*orbit.dolly).clamp(2.,100000.);
        let d=&self.document;
        let mut d=editor_camera::preview_document(d,&nav).map_err(|e|e.to_string())?;
        // The default exact inspection light was validated in the immutable
        // base. Orbit and Layout need not revalidate that unchanged light.
        if orbit.inspection_light()!=ItemOrbit::default().inspection_light(){
            let light=orbit.inspection_light();
            lighting::set_inspection_light(&mut d,light).map_err(|e|e.to_string())?;
        }
        if !orbit.shaded{aetherflow_headless::scene_render_settings::request_layout_viewport(&mut d);}
        if orbit.wireframe{aetherflow_headless::scene_render_settings::request_wireframe_viewport(&mut d,0.8);}
        Ok((d,self.time))
    }
}
pub(super) fn prepare_mesh_inspection(doc:&Document,composition:&str,ids:&std::collections::BTreeSet<String>,time:Time)->Result<PreparedMeshInspection,String>{
    prepare_owned_mesh_inspection(doc.clone(),composition,ids,time)
}
pub(super) fn prepare_owned_mesh_inspection(d:Document,composition:&str,ids:&std::collections::BTreeSet<String>,time:Time)->Result<PreparedMeshInspection,String>{
    prepare_owned_mesh_inspection_clock(d,composition,ids,time,time,false)
}
/// Geometry playback preserves original trim/source clock and holds framing
/// at one stable reference sample, so motion remains visible in the orbit.
pub(super) fn prepare_owned_mesh_inspection_clock(mut d:Document,composition:&str,ids:&std::collections::BTreeSet<String>,time:Time,fit_time:Time,preserve_timing:bool)->Result<PreparedMeshInspection,String>{
    use aetherflow_headless::{editor_camera,lighting};
    if !d.compositions.iter().any(|c|c.id==composition){return Err("Geometry inspector composition missing".into());}
    d.active_composition=Some(composition.into());
    if ids.is_empty()||!d.composition().layers.iter().any(|l|ids.contains(&l.id)&&l.scene_3d&&l.object_transform.is_some()){
        return Err("Geometry inspector requires an actual native 3D mesh layer".into());
    }
    editor::feature(&mut d,"render-engine-properties.v1");
    let c=d.composition_mut();c.width=512;c.height=512;c.scene_samples=1;c.render_engine.final_render.direct_lights=true;c.render_engine.final_render.direct_shadows=false;
    c.render_engine.final_render.diffuse_bounce=false;c.render_engine.final_render.scene_reflections=false;
    c.render_engine.preview=c.render_engine.final_render;
    for l in &mut c.layers{l.solo=false;l.visible=ids.contains(&l.id);if l.visible&&!preserve_timing{l.timing=None;}}
    for id in ids{if lighting::surface(&d,id).is_none(){lighting::set(&mut d,id,lighting::Surface::default(),lighting::Light::default()).map_err(|e|e.to_string())?;}}
    let navigation=editor_camera::Navigation::frame(&d,fit_time,Some(ids));
    // preview_document historically inserts exactly this native camera when
    // none exists; camera creation/validation is invariant across orbit.
    if !d.composition().layers.iter().any(|l|l.camera.is_some()){
        d=aetherflow_headless::scene3d::add_camera(&d).map_err(|e|e.to_string())?.0;
    }
    let light=ItemOrbit::default().inspection_light();
    lighting::set_inspection_light(&mut d,light).map_err(|e|e.to_string())?;
    Ok(PreparedMeshInspection{document:d,navigation,time})
}
pub(super) fn inspection_mesh_scene(doc:&Document,composition:&str,ids:&std::collections::BTreeSet<String>,orbit:ItemOrbit,time:Time)->Result<(Document,Time),String>{
    use aetherflow_headless::{editor_camera,lighting};
    if !doc.compositions.iter().any(|c|c.id==composition){return Err("Geometry inspector composition missing".into());}
    let mut d=doc.clone();
    d.active_composition=Some(composition.into());
    if ids.is_empty()||!d.composition().layers.iter().any(|l|ids.contains(&l.id)&&l.scene_3d&&l.object_transform.is_some()){
        return Err("Geometry inspector requires an actual native 3D mesh layer".into());
    }
    editor::feature(&mut d,"render-engine-properties.v1");
    let c=d.composition_mut();c.width=512;c.height=512;c.scene_samples=1;c.render_engine.final_render.direct_lights=true;c.render_engine.final_render.direct_shadows=false;
    c.render_engine.final_render.diffuse_bounce=false;c.render_engine.final_render.scene_reflections=false;
    c.render_engine.preview=c.render_engine.final_render;
    for l in &mut c.layers{l.solo=false;l.visible=ids.contains(&l.id);if l.visible{l.timing=None;}}
    for id in ids{if lighting::surface(&d,id).is_none(){lighting::set(&mut d,id,lighting::Surface::default(),lighting::Light::default()).map_err(|e|e.to_string())?;}}
    let mut nav=editor_camera::Navigation::frame(&d,time,Some(ids));nav.yaw=orbit.yaw;nav.pitch=orbit.pitch;nav.distance=(nav.distance*orbit.dolly).clamp(2.,100000.);
    let mut d=editor_camera::preview_document(&d,&nav).map_err(|e|e.to_string())?;
    let light=orbit.inspection_light();
    lighting::set_inspection_light(&mut d,light).map_err(|e|e.to_string())?;
    if !orbit.shaded{aetherflow_headless::scene_render_settings::request_layout_viewport(&mut d);}
    if orbit.wireframe{aetherflow_headless::scene_render_settings::request_wireframe_viewport(&mut d,0.8);}
    Ok((d,time))
}

#[cfg(test)]
fn item_gpu_preview(
    document: Document,
    asset: Option<aetherflow_headless::document::ProjectItem>,
    composition: Option<aetherflow_headless::document::Composition>,
    frame: i64,
    source_identity: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<std::sync::Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
    item_gpu_preview_at(
        document,
        asset,
        composition,
        frame,
        ITEM_DEFAULT_FPS,
        source_identity,
        cancelled,
    )
}

#[cfg(test)]
fn item_gpu_preview_at(
    document: Document, asset: Option<aetherflow_headless::document::ProjectItem>, composition: Option<aetherflow_headless::document::Composition>, frame:i64,rate:Time,source_identity:&str,cancelled:&dyn Fn()->bool,
)->Result<std::sync::Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>{
    item_gpu_preview_at_orbit(document,asset,composition,frame,rate,source_identity,None,aetherflow_headless::gpu_display::DisplayChannel::Rgb,cancelled)
}
fn item_gpu_preview_at_orbit(
    mut document: Document,
    asset: Option<aetherflow_headless::document::ProjectItem>,
    composition: Option<aetherflow_headless::document::Composition>,
    frame: i64,
    rate: Time,
    source_identity: &str,
    orbit:Option<ItemOrbit>,
    channel:aetherflow_headless::gpu_display::DisplayChannel,
    cancelled: &dyn Fn() -> bool,
) -> Result<std::sync::Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
    use aetherflow_headless::{gpu_display, gpu_frame::GpuFrame, render::Image, render::ImageRole};

    if cancelled() {
        return Err("Project item preview was cancelled".into());
    }
    let asset_identity = asset.clone();
    let composition_identity = composition.clone();
    let resident = if let Some(composition) = composition {
        document.active_composition = Some(composition.id);
        let time =
            evaluate::frame_time(document.composition(), frame).map_err(|e| e.to_string())?;
        render::at_time_gpu_auxiliary_preview_cancelable(&document, time, cancelled).map_err(|e| e.to_string())?
    } else {
        let asset = asset.ok_or_else(|| "Project item is no longer available".to_owned())?;
        let time = item_sample(frame, rate).map_err(|e| e.to_string())?;
        if asset.kind=="mesh" {
            let (source,time)=item_mesh_scene(&document,&asset.id,orbit.unwrap_or_default())?;
            render::at_time_gpu_preview_cancelable(&source,time,1,cancelled).map_err(|e|e.to_string())?
        } else if let Some(shape) = &asset.shape {
            let mut source = editor::blank();
            editor::feature(&mut source, "shape-masks.v1");
            // Large shapes are scaled to the Item Viewer thumbnail bounds.
            editor::feature(&mut source, "transform-2d.v1");
            if shape.kind == "bezier" {
                editor::feature(&mut source, "bezier-paths.v1");
            }
            let composition = source.composition_mut();
            let scale = (640. / asset.size[0]).min(360. / asset.size[1]).min(1.);
            composition.width = (asset.size[0] * scale).ceil().max(1.) as u32;
            composition.height = (asset.size[1] * scale).ceil().max(1.) as u32;
            let layer = &mut composition.layers[0];
            layer.shape = Some(shape.clone());
            layer.size = asset.size;
            layer.position = [0., 0.];
            layer.transform.scale = [scale, scale];
            layer.color_linear = asset.color_linear;
            let time = evaluate::frame_time(source.composition(), 0).map_err(|e| e.to_string())?;
            render::at_time_gpu_auxiliary_preview_cancelable(&source, time, cancelled).map_err(|e| e.to_string())?
        } else if asset.path_geometry.is_some()
            || asset.primitive.is_some()
            || matches!(asset.kind.as_str(), "text" | "mesh")
        {
            let (mut source, composition_id) =
                editor::composition_from_item(&document, &asset.id).map_err(|e| e.to_string())?;
            source.active_composition = Some(composition_id);
            let time =
                evaluate::frame_time(source.composition(), frame).map_err(|e| e.to_string())?;
            render::at_time_gpu_auxiliary_preview_cancelable(&source, time, cancelled).map_err(|e| e.to_string())?
        } else if asset.kind == "solid" {
            let alpha = asset.color_linear[3] as f32;
            let time = time.validated().map_err(|e| e.to_string())?;
            GpuFrame::upload_image(
                &Image {
                    role: ImageRole::Color,
                    width: 1,
                    height: 1,
                    time,
                    pixels: vec![[
                        asset.color_linear[0] as f32 * alpha,
                        asset.color_linear[1] as f32 * alpha,
                        asset.color_linear[2] as f32 * alpha,
                        alpha,
                    ]],
                },
                32,
                true,
            )
            .map_err(|e| e.to_string())?
        } else if asset.kind == "vector"
            || asset.path.as_deref().is_some_and(|path| {
                aetherflow_headless::media::gpu_native_artwork_kind(std::path::Path::new(path))
                    == Some(aetherflow_headless::media::GpuNativeArtworkKind::Vector)
            })
        {
            let path = asset
                .path
                .as_deref()
                .ok_or_else(|| "Project item source path is missing".to_owned())?;
            let path = std::path::Path::new(path);
            let (frame, key) = if aetherflow_headless::media::gpu_native_artwork_kind(path)
                == Some(aetherflow_headless::media::GpuNativeArtworkKind::Vector)
            {
                render::render_native_vector_source_gpu_cancelable(path, time, 32, true, cancelled)
            } else {
                render::render_vector_source_gpu_cancelable(path, time, 32, true, cancelled)
            }
            .map_err(|error| error.to_string())?;
            let expected_prefix = format!("asset|{}|", asset.id);
            if source_identity
                .strip_prefix(&expected_prefix)
                .is_none_or(|expected| expected != key)
            {
                return Err("Project item source changed while rendering its preview".into());
            }
            frame
        } else if matches!(asset.kind.as_str(), "image" | "video") {
            let path = asset
                .path
                .as_deref()
                .ok_or_else(|| "Project item source path is missing".to_owned())?;
            if cancelled() {
                return Err("Project item preview was cancelled".into());
            }
            let path = std::path::Path::new(path);
            let expected_prefix = format!("asset|{}|", asset.id);
            let resident = if asset.kind == "video" {
                let (decoded, key) =
                    aetherflow_headless::video_input_color::decode_for_item(&document,&asset,time,&|| cancelled())
                    .map_err(|e| e.to_string())?;
                if cancelled() {
                    return Err("Project item preview was cancelled".into());
                }
                if source_identity
                    .strip_prefix(&expected_prefix)
                    .is_none_or(|expected| expected != key)
                {
                    return Err("Project item source changed while rendering its preview".into());
                }
                aetherflow_headless::gpu_media::upload_video_frame_cached(
                    &key,
                    &decoded,
                    decoded.display_size[0],
                    decoded.display_size[1],
                    time,
                    32,
                    true,
                    &|| cancelled(),
                )
                .map_err(|e| e.to_string())?
            } else {
                let (decoded, key) =
                    aetherflow_headless::source_color::decode_for_item(
                        &document, &asset, cancelled,
                    )
                    .map_err(|e| e.to_string())?;
                if cancelled() {
                    return Err("Project item preview was cancelled".into());
                }
                if source_identity
                    .strip_prefix(&expected_prefix)
                    .is_none_or(|expected| expected != key)
                {
                    return Err("Project item source changed while rendering its preview".into());
                }
                aetherflow_headless::gpu_media::upload_static_decoded_cached(
                    &key,
                    &decoded,
                    decoded.width,
                    decoded.height,
                    time,
                    32,
                    true,
                )
                .map_err(|e| e.to_string())?
            };
            resident.as_ref().clone()
        } else {
            return Err(format!(
                "No GPU preview is available for {} items",
                asset.kind
            ));
        }
    };
    if cancelled() {
        return Err("Project item preview was cancelled".into());
    }
    if item_source_identity_at(
        &document,
        asset_identity.as_ref(),
        composition_identity.as_ref(),
        frame,
        rate,
    ) != source_identity
    {
        return Err("Project item source changed while rendering its preview".into());
    }
    gpu_display::prepare_canvas_channel(&resident, resident.width(), resident.height(), channel,cancelled)
        .map(std::sync::Arc::new)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
fn item_source_identity(
    document: &Document,
    asset: Option<&aetherflow_headless::document::ProjectItem>,
    composition: Option<&aetherflow_headless::document::Composition>,
    frame: i64,
) -> String {
    item_source_identity_at(document, asset, composition, frame, ITEM_DEFAULT_FPS)
}

fn item_source_identity_at(
    document: &Document,
    asset: Option<&aetherflow_headless::document::ProjectItem>,
    composition: Option<&aetherflow_headless::document::Composition>,
    frame: i64,
    rate: Time,
) -> String {
    use std::hash::{Hash, Hasher};
    let time = composition
        .and_then(|composition| evaluate::frame_time(composition, frame).ok())
        .unwrap_or_else(|| item_sample(frame, rate).unwrap_or(Time { num: 0, den: 1 }));
    if let Some(asset) = asset {
        let identity = asset.path.as_deref().map_or_else(
            || "no-path".to_owned(),
            |path| {
                let path = std::path::Path::new(path);
                let key = if asset.kind == "video" {
                    aetherflow_headless::video_input_color::key_for_item(document,asset,time)
                } else {
                    aetherflow_headless::media::gpu_source_cache_key(path)
                };
                key.unwrap_or_else(|error| format!("{}:{error}", path.display()))
            },
        );
        return format!("asset|{}|{identity}", asset.id);
    }
    let selected = {
        // Include every referenced file source in a composition preview. This
        // also invalidates the display when an external image is replaced
        // without a document revision change.
        document
            .assets
            .iter()
            .filter(|asset| asset.path.is_some())
            .collect::<Vec<_>>()
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for asset in selected {
        asset.id.hash(&mut hasher);
        if let Some(path) = asset.path.as_deref() {
            let path = std::path::Path::new(path);
            let identity = if asset.kind == "video" {
                aetherflow_headless::media::gpu_video_source_cache_key(path, time)
            } else {
                aetherflow_headless::media::gpu_source_cache_key(path)
            };
            match identity {
                Ok(identity) => identity.hash(&mut hasher),
                Err(error) => format!("{}:{error}", path.display()).hash(&mut hasher),
            }
        }
    }
    format!("composition|{:016x}", hasher.finish())
}

fn mask_index_after_move(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < to && (from + 1..=to).contains(&index) {
        index - 1
    } else if to < from && (to..from).contains(&index) {
        index + 1
    } else {
        index
    }
}

pub(crate) fn mask_outline_points(shape: &aetherflow_headless::document::Shape) -> Vec<[f64; 2]> {
    if shape.points.len() == 2 && matches!(shape.kind.as_str(), "rectangle" | "ellipse") {
        let a = shape.points[0];
        let b = shape.points[1];
        let left = a[0].min(b[0]);
        let right = a[0].max(b[0]);
        let top = a[1].min(b[1]);
        let bottom = a[1].max(b[1]);
        if shape.kind == "rectangle" {
            return vec![[left, top], [right, top], [right, bottom], [left, bottom]];
        }
        let center = [(left + right) * 0.5, (top + bottom) * 0.5];
        let rx = (right - left) * 0.5;
        let ry = (bottom - top) * 0.5;
        return (0..64)
            .map(|step| {
                let angle = std::f64::consts::TAU * step as f64 / 64.;
                [center[0] + rx * angle.cos(), center[1] + ry * angle.sin()]
            })
            .collect();
    }
    if shape.kind != "bezier" || shape.points.len() < 6 || !shape.points.len().is_multiple_of(3) {
        return shape.points.clone();
    }
    let vertices: Vec<_> = shape.points.chunks_exact(3).collect();
    let mut result = Vec::with_capacity(vertices.len() * 12);
    for i in 0..vertices.len() {
        let a = vertices[i];
        let b = vertices[(i + 1) % vertices.len()];
        for step in 0..12 {
            let t = step as f64 / 12.;
            let u = 1. - t;
            result.push([
                u.powi(3) * a[0][0]
                    + 3. * u * u * t * a[2][0]
                    + 3. * u * t * t * b[1][0]
                    + t.powi(3) * b[0][0],
                u.powi(3) * a[0][1]
                    + 3. * u * u * t * a[2][1]
                    + 3. * u * t * t * b[1][1]
                    + t.powi(3) * b[0][1],
            ]);
        }
    }
    result
}

/// Evaluate mask shapes for canvas selection overlays only when path keys exist.
/// Static masks retain the allocation-free base-shape path.
pub(crate) fn evaluated_mask_shapes_at_time(
    layer: &aetherflow_headless::document::Layer,
    time: aetherflow_headless::document::Time,
) -> aetherflow_headless::Result<Option<Vec<aetherflow_headless::document::Shape>>> {
    let has_animated_path = layer.tracks.iter().any(|track| {
        aetherflow_headless::mask_animation::address(&track.property)
            .is_some_and(|(_, leaf)| leaf == "path")
    });
    if has_animated_path {
        let masks = aetherflow_headless::mask_animation::evaluated_masks(layer, time)?;
        return Ok(Some(masks.into_iter().map(|mask| mask.shape).collect()));
    }
    Ok(None)
}

impl Studio {
    pub(super) fn enqueue_composition(&mut self) {
        if self.alpha.queue.len() >= 32 {
            self.status = "Render queue is full".into();
            return;
        }
        let settings = self.ux.prefs.render_defaults.clone().unwrap_or_default();
        let snap = self.session.snapshot();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut document = snap.document;
        export::set_image_format(&mut document, settings.image_format);
        if aetherflow_headless::color_finishing::output(&document)==aetherflow_headless::color_finishing::OutputProfile::Legacy {
            let _=aetherflow_headless::color_finishing::set_output(&mut document,settings.color_profile);
        }
        aetherflow_headless::provenance::attach(
            &mut document,
            std::path::Path::new(&self.path),
            self.ux.prefs.embed_project_path && self.target.as_ref().is_some_and(|(path,target)|path==&self.path && target.verify_saved().is_ok()),
        );
        self.alpha.queue.push_back(QueuedRender {
            enabled: true,
            document,
            revision: snap.revision,
            path: settings.folder.join(format!("AetherFlow Export {stamp}")),
            first: self.export_first,
            last: self.export_last,
            movie: settings.movie,
            codec: settings.codec,
            keep_sequence: settings.keep_sequence,
            conform_originals: false,
            delivery: None,
        });
        self.show_render_queue();
        self.status =
            "Composition queued. Adjust settings in Render Queue, then click Render.".into();
    }

    pub(super) fn run_queue(&mut self, ctx: &egui::Context) {
        if self.gpu_device_lost.is_some() {
            self.alpha.queue_running = false;
            return;
        }
        if self.export_job.is_some() || !self.alpha.queue_running {
            return;
        }
        let Some(index) = self.alpha.queue.iter().position(|item| item.enabled) else {
            self.alpha.queue_running = false;
            return;
        };
        let item = self.alpha.queue.remove(index).unwrap();
        let completed = Arc::new(AtomicI64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let encoding_movie = Arc::new(AtomicBool::new(false));
        let (tx, result) = mpsc::sync_channel(1);
        let progress = completed.clone();
        let cancelled = cancel.clone();
        let encoding = encoding_movie.clone();
        let repaint = ctx.clone();
        let path = if item.delivery.is_some() {
            item.path.clone()
        } else if item.movie && !item.keep_sequence {
            item.path.with_extension(item.codec.extension())
        } else {
            item.path.clone()
        };
        let output_path = path.clone();
        let total = item.last - item.first + 1;
        let composition_name = item.document.composition().name.clone();
        let started = std::time::Instant::now();
        std::thread::spawn(move || {
            let result = (|| {
                if let Some(delivery) = &item.delivery {
                    if aetherflow_headless::color_finishing::output(&item.document)!=aetherflow_headless::color_finishing::OutputProfile::Legacy{
                        return Err("This specialized delivery does not support selected color profiles; use Legacy or the regular Output Module.".into());
                    }
                    return delivery.render(&item, &cancelled, |n| {
                        progress.store(n, Ordering::Release);
                        if n == total {
                            encoding.store(true, Ordering::Release);
                        }
                        repaint.request_repaint();
                    });
                }
                let mut item = item;
                let gate = if item.conform_originals {
                    if !cfg!(unix) {
                        return Err(
                            "Verified final publication is not available on this platform.".into(),
                        );
                    }
                    let gate = aetherflow_headless::editorial_media::prepare_final_output(
                        &item.document,
                        &item.document.composition().id,
                        &cancelled,
                    )?;
                    gate.revalidate_sources()?;
                    item.document = gate.document().clone();
                    Some(gate)
                } else {
                    None
                };
                let stage = gate
                    .as_ref()
                    .map(|_| final_stage(&output_path))
                    .transpose()?;
                let publish_path = output_path.clone();
                let output_path = if let Some(stage) = &stage {
                    let name = publish_path
                        .file_name()
                        .ok_or("Final output name is missing")?;
                    let output = stage.0.join(name);
                    if !item.movie || item.keep_sequence {
                        item.path = output.clone();
                    }
                    output
                } else {
                    output_path
                };
                let finish = |mut report: export::Report| -> Result<export::Report, String> {
                    if let Some(gate) = &gate {
                        if cancelled.load(Ordering::Acquire) || report.status.contains("cancelled")
                        {
                            return Err("Final output cancelled before publication.".into());
                        }
                        if !report.status.starts_with("complete")
                            || report.status.contains("failed")
                        {
                            return Err(report.status);
                        }
                        if item.movie
                            && item.keep_sequence
                            && !output_path
                                .join(format!("Preview.{}", item.codec.extension()))
                                .is_file()
                        {
                            return Err("The finished movie is missing from staged output.".into());
                        }
                        gate.revalidate_sources()?;
                        storage::publish_new_output(&output_path, &publish_path)
                            .map_err(|error| error.to_string())?;
                        report.status = format!(
                            "{} · {} original substitutions verified",
                            report.status,
                            gate.substitutions().len()
                        );
                    }
                    Ok(report)
                };
                let output_profile=aetherflow_headless::color_finishing::output(&item.document);
                if item.movie {
                    output_profile.validate_movie_codec(item.codec).map_err(|e|e.to_string())?;
                    item.document.extensions.remove(export::IMAGE_OUTPUT);
                }
                if item.movie && !item.keep_sequence {
                    let result = movie::video_only(
                        &item.document,
                        item.revision,
                        &output_path,
                        (item.first, item.last),
                        item.codec,
                        &cancelled,
                        |n| {
                            progress.store(n, Ordering::Release);
                            if n == total {
                                encoding.store(true, Ordering::Release);
                            }
                            repaint.request_repaint();
                        },
                    )
                    .map_err(|e| e.to_string());
                    return result.and_then(&finish);
                }
                let notify=|n| {progress.store(n,Ordering::Release);repaint.request_repaint();};
                let result = if item.movie {
                    export::sequence_gpu_movie_intermediates_for_codec(&item.document,item.revision,&item.path,item.first,item.last,&cancelled,notify,item.codec)
                }else{
                    export::sequence_gpu(&item.document,item.revision,&item.path,item.first,item.last,&cancelled,notify)
                }
                .map_err(|e| e.to_string())
                .map(|mut report| {
                    if report.status == "complete" && item.movie {
                        encoding.store(true, Ordering::Release);
                        repaint.request_repaint();
                        report.status = match movie::helper() {
                            Some(helper) => match movie::encode_with_codec_profile(
                                &helper, &item.path, &cancelled, item.codec, output_profile,
                            ) {
                                Ok(status) => format!("complete; {} {status}", item.codec.label()),
                                Err(e) => {
                                    format!("{} complete; {} failed: {e}",if item.codec.hdr_profile().is_some(){"EXR32"}else{"PNG"},item.codec.label())
                                }
                            },
                            None => format!("{} complete; movie helper missing",if item.codec.hdr_profile().is_some(){"EXR32"}else{"PNG"}),
                        };
                    }
                    report
                });
                result.and_then(&finish)
            })();
            let _ = tx.send(result);
            repaint.request_repaint();
        });
        self.export_job = Some(ExportJob {
            completed,
            cancel,
            encoding_movie,
            composition_name,
            started,
            total,
            result,
            path,
        });
    }
    pub(super) fn alpha_windows(&mut self, ctx: &egui::Context) {
        if self.alpha.item_window {
            let mut open = true;
            let result = self
                .floating("Item viewer", [600., 440.])
                .open(&mut open)
                .show(ctx, |ui| {
                    self.item_viewer(ui, ctx);
                });
            if let Some(r) = result {
                self.floating_events(ctx, "Item viewer", &r.response);
                let bounds = r.response.rect;
                let clicked = ctx.input(|input| {
                    input.pointer.primary_pressed()
                        && input.pointer.interact_pos().is_some_and(|pos| {
                            bounds.contains(pos)
                                && ctx.layer_id_at(pos) == Some(r.response.layer_id)
                        })
                });
                if clicked {
                    self.ux.selected_panel = "Item viewer".into();
                }
                if self.ux.selected_panel == "Item viewer" {
                    ctx.layer_painter(r.response.layer_id).rect_stroke(
                        bounds.shrink(1.),
                        2.,
                        egui::Stroke::new(1., Color32::WHITE),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            self.alpha.item_window = open;
            if !open {
                if let Some(cancel) = &self.alpha.item_cancel {
                    cancel.store(true, std::sync::atomic::Ordering::Release);
                }
                self.alpha.item_pending = None;
                self.alpha.item_pending_key = None;
                self.alpha.item_cancel = None;
            }
        }
    }
    pub(super) fn queue_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if ui.button("Add composition").clicked() {
                self.dispatch("export", ctx);
            }
            if ui
                .button(if self.alpha.queue_running {
                    "Pause after current"
                } else {
                    "Render"
                })
                .clicked()
            {
                self.alpha.queue_running = !self.alpha.queue_running;
            }
            if ui.add_enabled(
                self.alpha.queue.iter().all(|job| job.delivery.is_none()),
                egui::Button::new("Save queue…"),
            ).on_disabled_hover_text("Approved deliveries are bound to this review session. Render or remove them before saving the queue.").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("Render Queue.json")
                    .save_file()
                {
                    match serde_json::to_vec_pretty(&self.alpha.queue)
                        .map_err(|e| e.to_string())
                        .and_then(|bytes| std::fs::write(path, bytes).map_err(|e| e.to_string()))
                    {
                        Ok(()) => self.status = "Pending render queue saved".into(),
                        Err(e) => self.status = e,
                    }
                }
            }
            if ui.button("Load queue…").clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    let result = (|| -> Result<VecDeque<QueuedRender>, String> {
                        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
                        if bytes.len() > 32 * 1024 * 1024 {
                            return Err("Queue exceeds 32 MB".into());
                        }
                        let jobs: VecDeque<QueuedRender> =
                            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                        if jobs.len() > 32 {
                            return Err("Queue exceeds 32 jobs".into());
                        }
                        for j in &jobs {
                            j.document.validate().map_err(|e| e.to_string())?;
                            export::validate_range(&j.document, j.first, j.last)
                                .map_err(|e| e.to_string())?;
                        }
                        Ok(jobs)
                    })();
                    match result {
                        Ok(jobs) => {
                            self.alpha.queue = jobs;
                            self.alpha.queue_running = false
                        }
                        Err(e) => self.status = e,
                    }
                }
            }
        });
        self.approved_delivery_ui(ui, ctx);
        if let Some(job) = &self.export_job {
            ui.separator();
            let completed = job.completed.load(Ordering::Acquire).clamp(0, job.total);
            let encoding = job.encoding_movie.load(Ordering::Acquire);
            let elapsed = job.started.elapsed().as_secs_f64();
            let elapsed_label = |seconds: f64| {
                let seconds = seconds.max(0.).ceil() as u64;
                format!("{}:{:02}", seconds / 60, seconds % 60)
            };
            ui.strong(&job.composition_name)
                .on_hover_text(job.path.display().to_string());
            ui.horizontal_wrapped(|ui| {
                ui.label(if encoding {
                    "Encoding video"
                } else {
                    "Rendering"
                });
                ui.weak(elapsed_label(elapsed));
                if !encoding && completed > 0 && completed < job.total {
                    ui.weak(format!(
                        "~{} left",
                        elapsed_label(elapsed * (job.total - completed) as f64 / completed as f64,)
                    ));
                }
            });
            ui.add(
                egui::ProgressBar::new(completed as f32 / job.total.max(1) as f32)
                    .text(format!("{completed} / {} frames", job.total)),
            );
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            if ui.button("Cancel current render").clicked() {
                job.cancel.store(true, Ordering::Release);
            }
        }
        ui.separator();
        if ui.small_button("Clear pending jobs").clicked() {
            self.alpha.queue.clear();
        }
        ui.strong(format!("{} pending", self.alpha.queue.len()));
        let mut remove = None;
        let mut swap = None;
        let pending_count = self.alpha.queue.len();
        let mut defaults = None;
        let mut presets_changed = false;
        let presets = &mut self.ux.prefs.output_presets;
        for (i, item) in self.alpha.queue.iter_mut().enumerate() {
            let old = (
                item.path.clone(),
                item.movie,
                item.codec,
                item.keep_sequence,
                export::image_format(&item.document),
                aetherflow_headless::color_finishing::output(&item.document),
            );
            ui.push_id(("render-job", i), |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(26, 29, 36))
                    .inner_margin(5.)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut item.enabled, "")
                                .on_hover_text("Include in next render");
                            ui.weak(format!("{}", i + 1));
                            ui.strong(&item.document.composition().name);
                            ui.weak(if item.enabled { "Queued" } else { "Unqueued" });
                            if i > 0 && ui.small_button("↑").clicked() {
                                swap = Some((i, i - 1));
                            }
                            if i + 1 < pending_count && ui.small_button("↓").clicked() {
                                swap = Some((i, i + 1));
                            }
                            if ui.small_button("×").on_hover_text("Remove job").clicked() {
                                remove = Some(i);
                            }
                        });
                        if let Some(delivery) = &item.delivery {
                            delivery.describe(ui, item);
                            ui.small("Settings are locked to this review. Remove the job to change them.");
                            return;
                        }
                        egui::CollapsingHeader::new("Render Settings")
                            .id_salt("settings")
                            .show(ui, |ui| {
                                let c = item.document.composition();
                                ui.small(format!(
                                    "Best · Full · {} × {} · {:.3} fps · revision {}",
                                    c.width,
                                    c.height,
                                    c.fps.seconds(),
                                    item.revision
                                ));
                                ui.horizontal(|ui| {
                                    if ui.small_button("Work Area").clicked() {
                                        (item.first, item.last) =
                                            timeline_layout::work_area(&item.document);
                                    }
                                    if ui.small_button("Full Composition").clicked() {
                                        item.first = 0;
                                        item.last = editor::timeline_frames(&item.document)
                                            .unwrap_or(1)
                                            - 1;
                                    }
                                });
                                let end = editor::timeline_frames(&item.document).unwrap_or(1) - 1;
                                icons::property_row(ui, "Start", |ui| {
                                    ui.add(icons::Number::new(&mut item.first).range(0..=item.last));
                                });
                                icons::property_row(ui, "End", |ui| {
                                    ui.add(icons::Number::new(&mut item.last).range(item.first..=end));
                                });
                                ui.weak(format!("{} frames", item.last - item.first + 1));
                                motion_settings(
                                    ui,
                                    &mut item.document.composition_mut().motion_blur,
                                );
                                editor::feature(&mut item.document, "motion-blur.v1");
                            });
                        egui::CollapsingHeader::new(format!(
                            "Output Module: {}",
                            if item.movie {
                                item.codec.label()
                            } else {
                                export::image_format(&item.document).label()
                            }
                        ))
                        .id_salt("output-module")
                        .show(ui, |ui| {
                            ui.checkbox(&mut item.conform_originals, "Final output · conform verified proxy links");
                            if item.conform_originals {
                                ui.small("Linked originals are rechecked before render and publication. Unmarked sources render as authored.");
                            }
                            let current = OutputPreset::from_job(item);
                            egui::ComboBox::from_id_salt("output-preset")
                                .selected_text(presets.iter().find(|(_, preset)| **preset == current)
                                    .map_or("Output presets", |(name, _)| name.as_str()))
                                .show_ui(ui, |ui| {
                                    for codec in movie::Codec::DELIVERY_OPTIONS {
                                        let preset = OutputPreset { codec: Some(codec), image_format: export::ImageFormat::Png8, keep_sequence: false, color_profile:codec.default_output_profile() };
                                        if ui.selectable_label(current == preset, preset.label()).clicked() {
                                            preset.apply(item);
                                        }
                                    }
                                    for image_format in export::ImageFormat::ALL {
                                        let preset = OutputPreset { codec: None, image_format, keep_sequence: false, color_profile:Default::default() };
                                        if ui.selectable_label(current == preset, preset.label()).clicked() {
                                            preset.apply(item);
                                        }
                                    }
                                    if !presets.is_empty() {
                                        ui.separator();
                                        for (name, preset) in presets.iter() {
                                            if ui.selectable_label(current == *preset, name).clicked() {
                                                preset.apply(item);
                                            }
                                        }
                                    }
                                });
                            ui.collapsing("Manage presets", |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.add(egui::TextEdit::singleline(&mut self.alpha.output_preset_name)
                                        .desired_width(140.).char_limit(64).hint_text("Preset name"));
                                    let name = self.alpha.output_preset_name.trim();
                                    if ui.add_enabled(!name.is_empty() && !presets.contains_key(name) && presets.len() < 32,
                                        egui::Button::new("Save current")).clicked() {
                                        presets.insert(name.to_owned(), OutputPreset::from_job(item));
                                        self.alpha.output_preset_name.clear();
                                        presets_changed = true;
                                    }
                                });
                                let mut remove = None;
                                for name in presets.keys() {
                                    ui.horizontal(|ui| {
                                        if ui.small_button("×").on_hover_text("Delete preset").clicked() {
                                            remove = Some(name.clone());
                                        }
                                        ui.label(name);
                                    });
                                }
                                if let Some(name) = remove {
                                    presets.remove(&name);
                                    presets_changed = true;
                                }
                            });
                            egui::ComboBox::from_id_salt("format")
                                .selected_text(if item.movie { "Video" } else { "Image sequence" })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut item.movie, false, "Image sequence");
                                    ui.selectable_value(&mut item.movie, true, "Video");
                                });
                            if item.movie {
                                ui.checkbox(&mut item.keep_sequence, if item.codec.hdr_profile().is_some(){"Keep linear Rec.2020 EXR32 sequence"}else if item.codec.high_bit(){"Keep PNG16 sequence"}else{"Keep PNG8 sequence"});
                                let prior_codec=item.codec;
                                egui::ComboBox::from_id_salt("codec")
                                    .selected_text(item.codec.label())
                                    .show_ui(ui, |ui| {
                                        for codec in movie::Codec::DELIVERY_OPTIONS {
                                            ui.selectable_value(
                                                &mut item.codec,
                                                codec,
                                                codec.label(),
                                            );
                                        }
                                    });
                                if item.codec!=prior_codec{if let Some(p)=item.codec.hdr_profile(){let _=aetherflow_headless::color_finishing::set_output(&mut item.document,p);}}
                                ui.small("Composition audio is included. ProRes 4444 preserves alpha.");
                                if item.codec.hdr_profile().is_some(){ui.small("Main10 HDR · explicit 32-bit HDR working precision · 203 nit reference · no SDR tone or mastering display metadata. Partial alpha flattens over black.");}
                                if item.codec.high_bit(){ui.small("High precision SDR: GPU PNG16 → native ARGB64 → 10/12-bit ProRes. Not HDR output.");}
                            } else {
                                let mut format=export::image_format(&item.document);
                                egui::ComboBox::from_id_salt("image-format").selected_text(format.label()).show_ui(ui,|ui|{for f in export::ImageFormat::ALL {ui.selectable_value(&mut format,f,f.label());}});
                                export::set_image_format(&mut item.document,format);
                                ui.small("PNG/TIFF are SDR; EXR uses straight linear RGB and preserves signed/HDR samples. Working bpc remains independent.");
                            }
                            {
                                use aetherflow_headless::color_finishing::{self,OutputProfile};
                                let old=color_finishing::output(&item.document);let mut profile=old;
                                let format=export::image_format(&item.document);
                                ui.label("Output color profile");
                                egui::ComboBox::from_id_salt("output-color-profile").selected_text(profile.label()).show_ui(ui,|ui|{
                                    for p in OutputProfile::DELIVERY{
                                        let allowed = if item.movie {p.supports_movie_codec(item.codec)}else{p.supports_image(format)};
                                        ui.add_enabled_ui(allowed && (item.delivery.is_none()||p==OutputProfile::Legacy),|ui|{ui.selectable_value(&mut profile,p,p.label());});
                                    }
                                });
                                if profile!=old{let _=color_finishing::set_output(&mut item.document,profile);}
                                if let Err(e)=if item.movie{profile.validate_movie_codec(item.codec)}else{profile.validate_image(format)}{
                                    ui.colored_label(Color32::LIGHT_RED,e.to_string());
                                }
                                if item.movie{if item.codec.hdr_profile().is_some(){ui.small("Native HDR Main10: Rec.2020 PQ or HLG matching codec. Raw EXR32 intermediate; rejects out-of-domain light instead of clipping. SDR tone mapping bypassed.");}else if item.codec.high_bit(){ui.small("High precision SDR: sRGB/Rec.709 or Display P3 (D65, sRGB transfer); genuine target-gamut PNG16. HDR video unsupported.");}else{ui.small("Legacy SDR sRGB/Rec.709 movies; kept PNG intermediates remain sRGB. For Display P3 use High Precision ProRes; for native HDR choose Main10 PQ or HLG.");}}
                                else{ui.small("Output profile converts the encoded pixels and describes them in the file; preview proof is independent.");}
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Output To:");
                            if ui
                                .link(if item.movie && !item.keep_sequence {
                                    item.path
                                        .with_extension(item.codec.extension())
                                        .display()
                                        .to_string()
                                } else {
                                    item.path.display().to_string()
                                })
                                .on_hover_text("Choose a new output folder")
                                .clicked()
                            {
                                if let Some(folder) = rfd::FileDialog::new()
                                    .set_title("Choose output parent folder")
                                    .pick_folder()
                                {
                                    item.path = folder.join(format!(
                                        "AetherFlow-{}-{}",
                                        std::process::id(),
                                        std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .unwrap_or_default()
                                            .as_millis()
                                    ));
                                }
                            }
                        });
                    });
            });
            if old
                != (
                    item.path.clone(),
                    item.movie,
                    item.codec,
                    item.keep_sequence,
                    export::image_format(&item.document),
                    aetherflow_headless::color_finishing::output(&item.document),
                )
            {
                defaults = Some(RenderDefaults {
                    image_format: export::image_format(&item.document),
                    color_profile: aetherflow_headless::color_finishing::output(&item.document),
                    folder: item
                        .path
                        .parent()
                        .unwrap_or(std::path::Path::new("."))
                        .to_path_buf(),
                    movie: item.movie,
                    codec: item.codec,
                    keep_sequence: item.keep_sequence,
                });
            }
        }
        if let Some(defaults) = defaults {
            self.ux.prefs.render_defaults = Some(defaults);
            presets_changed = true;
        }
        if presets_changed {
            self.save_preferences();
        }
        if let Some(i) = remove {
            self.alpha.queue.remove(i);
        }
        if let Some((a, b)) = swap {
            self.alpha.queue.swap(a, b);
        }
        ui.separator();
        for (path, status) in self.alpha.render_history.iter().rev().take(20) {
            ui.label(status);
            if ui
                .small_button(format!(
                    "Show {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ))
                .clicked()
            {
                let _ = std::process::Command::new("/usr/bin/open")
                    .arg(path)
                    .spawn();
            }
        }
    }
}

impl Studio {
    fn shapes_toolbar_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Rect {
        use icons::Icon;
        let active = matches!(self.alpha.tool, Tool::Rectangle | Tool::Ellipse);
        if active {
            self.alpha.last_shape_icon = Some(if self.alpha.tool == Tool::Ellipse {
                Icon::Ellipse
            } else {
                Icon::Rectangle
            });
        }
        let mut draw = None;
        let mut primitive = None;
        let menu = ui.menu_button("     ", |ui| {
            ui.set_min_width(165.);
            ui.strong("2D Shapes");
            for (tool, label, glyph) in [
                (Tool::Rectangle, "Rectangle", Icon::Rectangle),
                (Tool::Ellipse, "Ellipse", Icon::Ellipse),
            ] {
                if ui.selectable_label(active && self.alpha.shape_draw_item && self.alpha.tool == tool, label)
                    .on_hover_text("Draw a new editable Shape item in the composition").clicked()
                {
                    draw = Some((tool, glyph, true));
                    ui.close();
                }
            }
            ui.separator();
            ui.strong("3D Primitives");
            for (command, label, glyph) in [
                ("new_cube", "Cube", Icon::Cube),
                ("new_sphere", "Sphere", Icon::Cube),
                ("new_cylinder", "Cylinder", Icon::Cube),
                ("new_curve3d", "3D Curve", Icon::Pen),
                ("new_curve3d_circle", "3D Circle Curve", Icon::Pen),
            ] {
                if ui.button(label).on_hover_text(if command.starts_with("new_curve3d"){"Create a native editable 3D Bézier guide for Sweep or MoGraph"}else{"Create a native editable 3D primitive"}).clicked() {
                    primitive = Some((command, glyph));
                    ui.close();
                }
            }
            ui.separator();
            ui.strong("Mask Tools");
            for (tool, label, glyph) in [
                (Tool::Rectangle, "Rectangle Mask", Icon::Rectangle),
                (Tool::Ellipse, "Ellipse Mask", Icon::Ellipse),
            ] {
                if ui.selectable_label(active && !self.alpha.shape_draw_item && self.alpha.tool == tool, label)
                    .on_hover_text("Legacy draw tool: mask on a selected layer, shape when deselected").clicked()
                {
                    draw = Some((tool, glyph, false));
                    ui.close();
                }
            }
        });
        let rect = menu.response.rect;
        #[cfg(test)]
        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("shape-toolbar-rect"), rect));
        if active {
            ui.painter().rect_stroke(rect, 2., egui::Stroke::new(1., Color32::from_rgb(154, 130, 203)), egui::StrokeKind::Inside);
        }
        icons::paint(ui, rect.translate(egui::vec2(-2., 0.)), self.alpha.last_shape_icon.unwrap_or(Icon::Rectangle), Color32::from_gray(200));
        let tip = rect.right_bottom() - egui::vec2(3., 3.);
        ui.painter().add(egui::Shape::convex_polygon(
            vec![tip - egui::vec2(4., 0.), tip - egui::vec2(0., 4.), tip],
            Color32::from_gray(178),
            egui::Stroke::NONE,
        ));
        menu.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Shapes"));
        menu.response.on_hover_text("Shapes · 2D Shape items, 3D primitives and masks");
        if draw.is_some() || primitive.is_some() {
            if self.pen.drawing {
                self.commit_pen();
                if self.pen.drawing {
                    return rect;
                }
            }
        }
        if let Some((tool, glyph, source_item)) = draw {
            self.alpha.tool = tool;
            self.alpha.last_shape_icon = Some(glyph);
            self.alpha.shape_draw_item = source_item;
            self.alpha.gesture = None;
        } else if let Some((command, glyph)) = primitive {
            self.dispatch(command, ctx);
            self.alpha.tool = Tool::Select;
            self.alpha.last_shape_icon = Some(glyph);
            self.alpha.shape_draw_item = false;
            self.alpha.gesture = None;
        }
        rect
    }

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::Panel::top("tools").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                use icons::Icon;
                for (tool, icon, name) in [
                    (Tool::Select, Icon::Select, "Selection"),
                    (
                        Tool::Pen,
                        Icon::Pen,
                        "Pen · click / drag vertices; close first point or Enter",
                    ),
                    (Tool::Hand, Icon::Hand, "Hand · drag to pan"),
                    (Tool::Zoom, Icon::Zoom, "Zoom · Shift to zoom out"),
                    (Tool::Rectangle, Icon::Rectangle, "Shapes"),
                    (Tool::Text, Icon::Text, "Text · click in Composition"),
                    (Tool::Orbit, Icon::Orbit, "Orbit 3D"),
                    (
                        Tool::RotoBrush,
                        Icon::RotoBrush,
                        "Roto Brush · double-click a footage layer to paint",
                    ),
                ] {
                    if tool == Tool::Pen {
                        let active =
                            matches!(self.alpha.tool, Tool::Pen | Tool::Points | Tool::Tangent);
                        if active {
                            self.alpha.last_path_tool = Some(self.alpha.tool);
                        }
                        let displayed = self.alpha.last_path_tool.unwrap_or(Tool::Pen);
                        let displayed_icon = match displayed {
                            Tool::Points => Icon::Points,
                            Tool::Tangent => Icon::Tangent,
                            _ => Icon::Pen,
                        };
                        let menu = ui.menu_button("     ", |ui| {
                            ui.set_min_width(0.);
                            ui.vertical(|ui| {
                                for (choice, glyph, help) in [
                                    (Tool::Pen, Icon::Pen, "Pen · draw a path"),
                                    (
                                        Tool::Points,
                                        Icon::Points,
                                        "Path selection · select and move vertices",
                                    ),
                                    (
                                        Tool::Tangent,
                                        Icon::Tangent,
                                        "Convert point · edit tangents or make a corner",
                                    ),
                                ] {
                                    if icons::button(ui, glyph, self.alpha.tool == choice, help)
                                        .clicked()
                                    {
                                        if self.pen.drawing
                                            && matches!(choice, Tool::Points | Tool::Tangent)
                                        {
                                            self.commit_pen();
                                            if self.pen.drawing {
                                                continue;
                                            }
                                        }
                                        self.alpha.tool = choice;
                                        self.alpha.last_path_tool = Some(choice);
                                        self.alpha.gesture = None;
                                        ui.close();
                                    }
                                }
                            });
                            if !self.pen.drawing {
                                ui.separator();
                                ui.small("Pen creation mode");
                                if self.pen_creation_modes(ui) { ui.close(); }
                            }
                        });
                        let rect = menu.response.rect;
                        if active {
                            ui.painter().rect_stroke(
                                rect,
                                2.,
                                egui::Stroke::new(1., Color32::from_rgb(154, 130, 203)),
                                egui::StrokeKind::Inside,
                            );
                        }
                        icons::paint(
                            ui,
                            rect.translate(egui::vec2(-2., 0.)),
                            displayed_icon,
                            Color32::from_gray(200),
                        );
                        let tip = rect.right_bottom() - egui::vec2(3., 3.);
                        ui.painter().add(egui::Shape::convex_polygon(
                            vec![tip - egui::vec2(4., 0.), tip - egui::vec2(0., 4.), tip],
                            Color32::from_gray(178),
                            egui::Stroke::NONE,
                        ));
                        menu.response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Pen tools")
                        });
                        menu.response.on_hover_text(
                            "Pen tools · draw paths, select vertices, edit tangents and choose creation mode",
                        );
                        continue;
                    }
                    if tool == Tool::Rectangle {
                        self.shapes_toolbar_menu(ui, ctx);
                        continue;
                    }
                    if icons::button(ui, icon, self.alpha.tool == tool, name).clicked() {
                        if self.pen.drawing && matches!(tool, Tool::Points | Tool::Tangent) {
                            self.commit_pen();
                            if self.pen.drawing {
                                continue;
                            }
                        }
                        self.alpha.tool = tool;
                        self.alpha.gesture = None;
                    }
                }
                ui.separator();
                if icons::button(ui, Icon::Fit, false, "Fit composition").clicked() {
                    self.zoom = 1.;
                    self.alpha.pan = Vec2::ZERO;
                }
                if icons::button(ui, Icon::Save, false, "Save project").clicked() {
                    self.save(false);
                }
                if icons::button(ui, Icon::Queue, self.alpha.queue_open, "Render queue").clicked() {
                    self.show_render_queue();
                }
                ui.menu_button("Effects System", |ui| self.effects_system_menu(ui));
                if self.capability_tools.external.is_some() {
                    let label = if self.capability_tools.ticket.is_some() {"MCP · review"} else {"MCP · connected"};
                    if ui.button(label).on_hover_text("Local external assistant connected. Click for scope, review or revoke.").clicked() {
                        self.open_external_assistant_settings();
                    }
                }
                if icons::button(
                    ui,
                    Icon::Composition,
                    self.ux.split_item,
                    "Split Composition and Item viewers",
                )
                .clicked()
                {
                    self.toggle_split_view();
                }
                let workspace_menu = ui.menu_button("    ", |ui| {
                    for name in [
                        "Project",
                        "Properties",
                        "Alignment",
                        "Timeline",
                        "Composition",
                        "Effects",
                        "Item viewer",
                    ] {
                        ui.menu_button(name, |ui| {
                            for (id, label) in [
                                ("left", "Dock left"),
                                ("right", "Dock right"),
                                ("bottom", "Dock bottom"),
                                ("floating", "Float"),
                            ] {
                                if ui.button(label).clicked() {
                                    self.dock_panel_edge(name, id);
                                    self.workspace_generation += 1;
                                    ui.close();
                                }
                            }
                        });
                    }
                    if ui
                        .checkbox(&mut self.ux.split_item, "Split Composition and Item views")
                        .changed()
                    {
                        self.alpha.item_view = false;
                    }
                    ui.checkbox(&mut self.ux.effects_open, "Effects panel");
                    if ui.button("Save workspace").clicked() {
                        self.save_preferences();
                        self.status = self.ux.preference_error.clone();
                    }
                    ui.checkbox(&mut self.alpha.item_window, "Separate Item viewer");
                    if ui.button("Reset layout").clicked() {
                        self.ux.prefs.docks.clear();
                        self.ux.split_item = false;
                        self.ux.effects_open = false;
                        self.alpha.float_project = false;
                        self.alpha.float_inspector = false;
                        self.alpha.float_timeline = false;
                        self.alpha.pan = Vec2::ZERO;
                        self.alpha.panel_positions.clear();
                        self.alpha.panel_sizes.clear();
                        self.alpha.panel_drag = None;
                        self.alpha.item_window = false;
                        self.dispatch("reset", ctx);
                        ui.close();
                    }
                });
                workspace_menu.response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Workspace layout")
                });
                icons::paint(
                    ui,
                    workspace_menu.response.rect,
                    Icon::Workspace,
                    Color32::from_gray(178),
                );
                workspace_menu.response.on_hover_text("Workspace layout");
            });
        });
    }
    pub(super) fn viewer_tool_events(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        rect: Rect,
        scale: f32,
    ) {
        if self.dialog_open() {
            return;
        }
        let viewport = self.ux.viewer_rect.unwrap_or(rect);
        if let Some(pos) = ctx
            .pointer_hover_pos()
            .filter(|p| viewport.contains(*p) && ctx.layer_id_at(*p) == Some(ui.layer_id()))
        {
            let delta = ctx.input_mut(|i| {
                let d = i.smooth_scroll_delta.y;
                i.smooth_scroll_delta = Vec2::ZERO;
                d
            });
            if delta != 0. {
                let old = self.zoom;
                self.zoom = (old * (delta * 0.003).exp()).clamp(0.1, 8.);
                let relative = pos - viewport.center();
                self.alpha.pan = relative - (relative - self.alpha.pan) * (self.zoom / old);
            }
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Middle,
                    pressed: true,
                    ..
                } if viewport.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id()) => {
                    self.ux.middle_zoom = Some(pos);
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(previous) = self.ux.middle_zoom.replace(pos) {
                        let old = self.zoom;
                        self.zoom = (old * ((previous.y - pos.y) * 0.01).exp()).clamp(0.1, 8.);
                        let relative = pos - viewport.center();
                        self.alpha.pan = relative - (relative - self.alpha.pan) * (self.zoom / old);
                    } else {
                        self.ux.middle_zoom = None;
                    }
                }
                egui::Event::PointerButton {
                    button: egui::PointerButton::Middle,
                    pressed: false,
                    ..
                }
                | egui::Event::WindowFocused(false) => {
                    self.ux.middle_zoom = None;
                    self.ux.anchor_drag = None;
                    self.authoring.scale_drag = None;
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    self.ux.middle_zoom = None;
                    self.ux.anchor_drag = None;
                    self.authoring.scale_drag = None;
                }
                _ => (),
            }
        }
        if matches!(
            self.alpha.tool,
            Tool::Select | Tool::RotoBrush | Tool::Pen | Tool::Points | Tool::Tangent | Tool::Text
        ) || self.dialog_open()
        {
            return;
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if rect.contains(pos)
                    && ui.clip_rect().contains(pos)
                    && ctx.layer_id_at(pos) == Some(ui.layer_id()) =>
                {
                    self.playing = false;
                    self.alpha.gesture = Some((pos, pos));
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some((_, last)) = &mut self.alpha.gesture {
                        *last = pos;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some((start, _)) = self.alpha.gesture.take() {
                        let delta = pos - start;
                        let tool = self.alpha.tool;
                        match tool {
                            Tool::Hand => self.alpha.pan += delta,
                            Tool::Zoom => {
                                self.zoom = (self.zoom
                                    * if ctx.input(|i| i.modifiers.shift) {
                                        0.8
                                    } else {
                                        1.25
                                    })
                                .clamp(0.1, 8.)
                            }
                            Tool::Orbit => {
                                if let Some(layer) =
                                    self.layer().filter(|l| l.object_transform.is_some())
                                {
                                    if self.flush_fields() {
                                        let x =
                                            evaluate::value(&layer, "objectRotationX", self.time())
                                                .unwrap()
                                                .as_f64()
                                                .unwrap();
                                        let y =
                                            evaluate::value(&layer, "objectRotationY", self.time())
                                                .unwrap()
                                                .as_f64()
                                                .unwrap();
                                        self.apply(vec![
                                            editor::property(
                                                &layer,
                                                "objectRotationX",
                                                serde_json::json!(x + delta.y as f64 * 0.5),
                                                self.time(),
                                                false,
                                            ),
                                            editor::property(
                                                &layer,
                                                "objectRotationY",
                                                serde_json::json!(y + delta.x as f64 * 0.5),
                                                self.time(),
                                                false,
                                            ),
                                        ]);
                                    }
                                }
                            }
                            Tool::Rectangle | Tool::Ellipse
                                if delta.length() > 3. && self.flush_fields() =>
                            {
                                let a = [
                                    ((start.x - rect.left()) / scale) as f64,
                                    ((start.y - rect.top()) / scale) as f64,
                                ];
                                let b = [
                                    ((pos.x - rect.left()) / scale) as f64,
                                    ((pos.y - rect.top()) / scale) as f64,
                                ];
                                self.draw_geometry(a, b);
                                if matches!(tool, Tool::Rectangle | Tool::Ellipse) {
                                    self.alpha.tool = Tool::Select;
                                }
                            }
                            _ => (),
                        }
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => self.alpha.gesture = None,
                _ => (),
            }
        }
        if let Some((a, b)) = self.alpha.gesture {
            let r = Rect::from_two_pos(a, b);
            let stroke = egui::Stroke::new(1.5, Color32::from_rgb(100, 220, 225));
            if self.alpha.tool == Tool::Ellipse {
                ui.painter().add(egui::Shape::ellipse_stroke(
                    r.center(),
                    r.size() * 0.5,
                    stroke,
                ));
            } else {
                ui.painter()
                    .rect_stroke(r, 0., stroke, egui::StrokeKind::Inside);
            }
        }
    }
    fn draw_geometry(&mut self, a: [f64; 2], b: [f64; 2]) {
        use aetherflow_headless::document::{Mask, Shape};
        let mut next = self.session.snapshot().document;
        if self.alpha.shape_draw_item {
            let origin = [a[0].min(b[0]), a[1].min(b[1])];
            let size = [(a[0] - b[0]).abs().max(1.), (a[1] - b[1]).abs().max(1.)];
            match aetherflow_headless::shape_contents::create_item_layer_at(
                &next,
                self.alpha.tool == Tool::Ellipse,
                origin,
                size,
            ) {
                Ok((document, source, layer)) => {
                    self.replace_project(document);
                    self.project_selection = source;
                    self.select_layer(&layer);
                }
                Err(error) => self.status = error.to_string(),
            }
            self.alpha.shape_draw_item = false;
            return;
        }
        if next.composition().layers.iter().any(|layer| {
            layer.id == self.selected
                && (layer.scene_3d || layer.camera.is_some() || workspace::is_audio(&next, layer))
        }) {
            self.status = "Draw masks on a 2D visual layer; disable its 3D switch first".into();
            return;
        }

        editor::feature(&mut next, "shape-masks.v1");
        let adjustment_inverse = if let Some(layer) = next.composition().layers.iter()
            .find(|layer| layer.id == self.selected && layer.kind == "adjustment") {
            match parenting::world(&next, layer, self.time()).and_then(parenting::inverse) {
                Ok(inverse) => {
                    editor::feature(&mut next, "masked-adjustment-layers.v1");
                    Some(inverse)
                }
                Err(error) => { self.status = error.to_string(); return; }
            }
        } else { None };
        let kind = if matches!(self.alpha.tool, Tool::Ellipse) {
            "ellipse"
        } else {
            "rectangle"
        };
        if next
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == self.selected)
        {
            if let Some(layer) = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == self.selected)
            {
                let (p, _) = evaluate::layer_values(layer, self.time()).unwrap();
                let tr = evaluate::transform(layer, self.time()).unwrap();
                layer.masks.push(Mask {
                    id: None,
                    name: None,
                    shape: Shape {
                        kind: kind.into(),
                        points: if let Some(inverse) = adjustment_inverse {
                            vec![parenting::point(inverse,a), parenting::point(inverse,b)]
                        } else { vec![evaluate::local(a, p, &tr), evaluate::local(b, p, &tr)] },
                    },
                    inverted: false,
                    enabled: true,
                    mode: "add".into(),
                    opacity: 1.,
                    feather: 0.,
                    feather_y: None,
                    expansion: 0.,
                });
                let _ = aetherflow_headless::mask_animation::ensure_all_ids(layer);
            }
            editor::feature(
                &mut next,
                aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
            );
            self.replace_project(next);
        } else {
            let mut layer = editor::blank().composition().layers[0].clone();
            let id = editor::unique_layer_id(&next);
            layer.id = id.clone();
            layer.name = format!(
                "{} shape",
                if kind == "ellipse" {
                    "Ellipse"
                } else {
                    "Rectangle"
                }
            );
            layer.position = [a[0].min(b[0]), a[1].min(b[1])];
            layer.size = [(a[0] - b[0]).abs().max(1.), (a[1] - b[1]).abs().max(1.)];
            layer.color_linear = [0.5, 0.2, 0.9, 1.];
            layer.opacity = 1.;
            layer.tracks.clear();
            layer.shape = Some(Shape {
                kind: kind.into(),
                points: vec![[0., 0.], layer.size],
            });
            let source = id.clone();
            next.assets
                .push(aetherflow_headless::document::ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    id: source.clone(),
                    name: layer.name.clone(),
                    kind: "solid".into(),
                    size: layer.size,
                    color_linear: layer.color_linear,
                    shape: layer.shape.clone(),
                    path: None,
                    duration: None,
                });
            layer.source = Some(source.clone());
            editor::feature(&mut next, "project-items.v1");
            editor::feature(&mut next, "project-shapes.v1");
            editor::feature(&mut next, "transform-2d.v1");
            editor::center_new_layer_anchor(&mut layer);
            self.project_selection = source;
            let id = editor::unique_layer_id(&next);
            layer.id = id.clone();
            next.composition_mut().layer_order.push(id.clone());
            next.composition_mut().layers.push(layer);
            self.replace_project(next);
            self.select_layer(&id);
        }
    }
    pub(super) fn mask_controls(&mut self, ui: &mut egui::Ui) {
        self.mask_controls_scoped(ui,true);
    }
    pub(super) fn mask_controls_in_properties_card(&mut self,ui:&mut egui::Ui){
        self.mask_controls_scoped(ui,false);
    }
    fn mask_controls_scoped(&mut self,ui:&mut egui::Ui,show_heading:bool){
        let Some(layer) = self.layer() else {
            return;
        };
        if layer.masks.is_empty() {
            return;
        }
        if show_heading {ui.separator();ui.strong("Masks");}
        let mut masks = layer.masks.clone();
        let expected_masks = masks.clone();
        let mut changed = false;
        let mut property_edits = Vec::new();
        let mut mask_action = None;
        let mut rename_action: Option<ux::MaskRenameDraft> = None;
        let mut reorder = None;
        let expected_session = self.session.snapshot().session_id;
        let expected_revision = self.session.revision();
        let mask_count = masks.len();
        let evaluated_masks =
            aetherflow_headless::mask_animation::evaluated_masks(&layer, self.time()).ok();
        for (i, m) in masks.iter_mut().enumerate() {
            let sampled = evaluated_masks
                .as_ref()
                .and_then(|masks| masks.get(i))
                .cloned()
                .unwrap_or_else(|| m.clone());
            let selected = self
                .pen
                .target
                .as_ref()
                .is_some_and(|(target, index)| target == &layer.id && *index == Some(i));
            let row = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                m.id.as_ref().map_or_else(
                    || ui.make_persistent_id(("mask-module-legacy", &layer.id, i)),
                    |id| ui.make_persistent_id(("mask-module", &layer.id, id)),
                ),
                false,
            )
            .show_header(ui, |ui| {
                let editing = self
                    .ux
                    .mask_rename
                    .as_ref()
                    .is_some_and(|draft| draft.layer_id == layer.id && draft.index == i);
                let label = if editing {
                    let draft = self.ux.mask_rename.as_mut().unwrap();
                    let response =
                        ui.add(egui::TextEdit::singleline(&mut draft.name).desired_width(110.));
                    if draft.focus {
                        response.request_focus();
                        draft.focus = false;
                    }
                    if response.lost_focus()
                        || ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        rename_action = Some(draft.clone());
                    }
                    ui.label(format!(
                        "{} · {}",
                        aetherflow_headless::mask_animation::display_name(m, i),
                        m.shape.kind
                    ))
                } else {
                    let response = ui.selectable_label(
                        selected,
                        format!(
                            "{} · {}",
                            aetherflow_headless::mask_animation::display_name(m, i),
                            m.shape.kind
                        ),
                    );
                    if response.double_clicked() {
                        self.ux.mask_rename = Some(ux::MaskRenameDraft {
                            layer_id: layer.id.clone(),
                            index: i,
                            name: aetherflow_headless::mask_animation::display_name(m, i),
                            focus: true,
                            session_id: expected_session,
                            revision: expected_revision,
                            mask_id: m.id.clone(),
                            expected_mask: m.clone(),
                        });
                    }
                    response
                };
                if icons::button(
                    ui,
                    if m.enabled {
                        icons::Icon::Eye
                    } else {
                        icons::Icon::EyeOff
                    },
                    m.enabled,
                    if m.enabled {
                        "Disable mask"
                    } else {
                        "Enable mask"
                    },
                )
                .clicked()
                {
                    m.enabled = !m.enabled;
                    changed = true;
                }
                if ui
                    .add_enabled(i > 0 && !layer.scene_3d, egui::Button::new("↑"))
                    .on_hover_text("Move mask up")
                    .clicked()
                {
                    reorder = Some((i, i - 1));
                }
                if ui
                    .add_enabled(
                        i + 1 < mask_count && !layer.scene_3d,
                        egui::Button::new("↓"),
                    )
                    .on_hover_text("Move mask down")
                    .clicked()
                {
                    reorder = Some((i, i + 1));
                }
                label
            })
            .body_unindented(|ui| {
                ui.horizontal_wrapped(|ui| {
                    changed |= ui.checkbox(&mut m.inverted, "Invert").changed();
                    let mut occlusion=m.is_occlusion();
                    if ui.add_enabled(!layer.scene_3d&&layer.kind=="solid",egui::Checkbox::new(&mut occlusion,"Occlusion"))
                        .on_hover_text("Hide this layer behind the drawn foreground blocker. Only this layer is affected; existing tracker analysis is unchanged. Off restores the original mask mode.").changed(){
                        m.set_occlusion(occlusion);changed=true;
                    }
                    ui.add_enabled_ui(!occlusion,|ui|{
                        egui::ComboBox::from_id_salt(("mask-mode", &layer.id, i))
                            .selected_text(m.ordinary_mode().to_owned())
                            .width(88.)
                            .show_ui(ui, |ui| {
                                for mode in ["add","subtract","intersect","difference","lighten","darken"] {
                                    changed |= ui.selectable_value(&mut m.mode, mode.into(), mode).changed();
                                }
                            });
                    });
                    if ui.small_button("×").on_hover_text("Remove mask").clicked() {
                        mask_action = Some((i, false));
                    }
                });
                let edit_path = icons::property_columns(
                    ui,
                    icons::PROPERTY_ANIMATION_GUTTER,
                    |ui| self.mask_key_controls(ui, &layer, i, "path"),
                    |ui, _| {
                        ui.label("Path");
                    },
                    |ui| {
                        ui.small_button(if selected { "Editing" } else { "Edit path" })
                            .clicked()
                    },
                );
                if edit_path {
                    self.edit_pen_path(&layer, Some(i));
                }
                let y_keyed = m.id.as_deref().is_some_and(|id|layer.tracks.iter().any(|t|
                    aetherflow_headless::mask_animation::address(&t.property)==Some((id,"featherY"))));
                let mut unlinked = sampled.feather_y.is_some();
                let link_response = ui.add_enabled(!y_keyed,egui::Checkbox::new(&mut unlinked,"Separate Feather X/Y"))
                    .on_hover_text("Unlink horizontal and vertical feather. Remove Feather Y animation before relinking.");
                if link_response.changed() {
                    m.feather_y = unlinked.then_some(sampled.feather);
                    changed = true;
                }
                for (leaf, title, value, minimum, maximum, suffix, scale) in [
                    ("opacity", "Opacity", sampled.opacity, 0.0, 1.0, "%", 100.0),
                    (
                        "feather",
                        if unlinked {"Feather X"} else {"Feather"},
                        sampled.feather,
                        0.0,
                        500.0,
                        " px",
                        1.0,
                    ),
                    ("featherY","Feather Y",sampled.feather_y.unwrap_or(sampled.feather),0.,500.," px",1.),
                    (
                        "expansion",
                        "Expansion",
                        sampled.expansion,
                        -500.0,
                        500.0,
                        " px",
                        1.0,
                    ),
                ] {
                    if leaf=="featherY" && !unlinked {continue;}
                    icons::property_columns(
                        ui,
                        icons::PROPERTY_ANIMATION_GUTTER,
                        |ui| self.mask_key_controls(ui, &layer, i, leaf),
                        |ui, _| {
                            ui.add(egui::Label::new(title).truncate().halign(egui::Align::LEFT));
                        },
                        |ui| {
                            let mut display = value * scale;
                            let response = ui.add(
                                icons::Number::new(&mut display)
                                    .range(minimum * scale..=maximum * scale)
                                    .suffix(suffix),
                            );
                            if response.changed() {
                                property_edits.push((i, leaf, serde_json::json!(display / scale)));
                            }
                        },
                    );
                }
            });
            row.1.inner.clone().context_menu(|ui| {
                if ui
                    .add_enabled(
                        !layer.scene_3d && mask_count < 32,
                        egui::Button::new("Duplicate mask"),
                    )
                    .clicked()
                {
                    mask_action = Some((i, true));
                    ui.close();
                }
                if ui
                    .add_enabled(!layer.scene_3d, egui::Button::new("Remove mask"))
                    .clicked()
                {
                    mask_action = Some((i, false));
                    ui.close();
                }
            });
            if row.1.inner.clicked() {
                self.select_pen_path(&layer, Some(i));
            }
        }
        if let Some((index, duplicate)) = mask_action {
            if masks != expected_masks {
                self.status =
                    "Mask action cancelled because mask controls changed in the same frame".into();
            } else {
                self.edit_mask_stack(
                    &layer.id,
                    &expected_masks,
                    index,
                    duplicate,
                    expected_session,
                    expected_revision,
                );
            }
            return;
        }
        if let Some(draft) = rename_action {
            self.rename_mask(draft);
            self.ux.mask_rename = None;
            return;
        }
        if let Some((from, to)) = reorder {
            self.reorder_mask_stack(&layer.id, masks, from, to, expected_revision);
            return;
        }
        if changed && self.flush_fields() {
            let mut d = self.session.snapshot().document;
            if masks.iter().any(|m|m.feather_y.is_some()) {
                editor::feature(&mut d,aetherflow_headless::mask_animation::FEATURE_FEATHER_AXES);
            }
            if masks.iter().any(|m|m.is_occlusion()){
                editor::feature(&mut d,aetherflow_headless::mask_animation::FEATURE_OCCLUSION);
            }

            {
                let Some(target_layer) = d
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|l| l.id == layer.id)
                else {
                    return;
                };
                target_layer.masks = masks;
                if let Err(error) =
                    aetherflow_headless::mask_animation::ensure_all_ids(target_layer)
                {
                    self.status = error.to_string();
                    return;
                }
            }
            editor::feature(
                &mut d,
                aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
            );
            self.replace_project(d);
        }
        for (index, leaf, value) in property_edits {
            self.edit_mask_property(&layer.id, index, leaf, value);
        }
    }

    pub(super) fn rename_mask(&mut self, draft: ux::MaskRenameDraft) {
        if !self.mask_edit_guard("rename") {
            return;
        }
        if !self.flush_fields() {
            return;
        }
        let snapshot = self.session.snapshot();
        if snapshot.session_id != draft.session_id || snapshot.revision != draft.revision {
            self.status = "Mask rename cancelled because the document changed".into();
            return;
        }
        let Some(current_layer) = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == draft.layer_id)
        else {
            self.status = "Mask layer is missing".into();
            return;
        };
        let Some(current_mask) = current_layer.masks.get(draft.index) else {
            self.status = "Mask is missing".into();
            return;
        };
        if current_mask != &draft.expected_mask || current_mask.id != draft.mask_id {
            self.status = "Mask rename cancelled because its target changed".into();
            return;
        }
        let mut next = snapshot.document;
        let Some(layer) = next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == draft.layer_id)
        else {
            self.status = "Mask layer is missing".into();
            return;
        };
        if let Err(error) = aetherflow_headless::mask_animation::ensure_all_ids(layer) {
            self.status = error.to_string();
            return;
        }
        if let Err(error) =
            aetherflow_headless::mask_animation::rename(layer, draft.index, &draft.name)
        {
            self.status = error.to_string();
            return;
        }
        editor::feature(
            &mut next,
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
        );
        if let Err(error) = next.validate() {
            self.status = error.to_string();
            return;
        }
        self.replace_project(next);
    }

    pub(super) fn edit_mask_property(
        &mut self,
        layer_id: &str,
        index: usize,
        leaf: &str,
        value: serde_json::Value,
    ) {
        if !self.mask_edit_guard("edit") {
            return;
        }
        if !self.flush_fields() {
            return;
        }
        let snapshot = self.session.snapshot();
        let mut next = snapshot.document.clone();
        if leaf=="featherY" {
            editor::feature(&mut next,aetherflow_headless::mask_animation::FEATURE_FEATHER_AXES);
        }
        editor::feature(
            &mut next,
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
        );
        let (property, tracked) = {
            let Some(layer) = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
            else {
                self.status = "Mask layer is missing".into();
                return;
            };
            if let Err(error) = aetherflow_headless::mask_animation::ensure_all_ids(layer) {
                self.status = error.to_string();
                return;
            }
            let Some(mask) = layer.masks.get(index) else {
                self.status = "Mask is missing".into();
                return;
            };
            let mask_id = mask.id.clone().unwrap();
            let property = aetherflow_headless::mask_animation::property(&mask_id, leaf);
            let tracked = layer.tracks.iter().any(|track| track.property == property);
            if !tracked {
                if let Err(error) = aetherflow_headless::mask_animation::set_base_property(
                    layer, &mask_id, leaf, &value,
                ) {
                    self.status = error.to_string();
                    return;
                }
            }
            (property, tracked)
        };
        if tracked {
            editor::feature(
                &mut next,
                aetherflow_headless::mask_animation::FEATURE_ANIMATED,
            );
            let layer = next
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .unwrap();
            let command = editor::property(layer, &property, value, self.time(), false);
            self.apply(vec![Command::ReplaceDocument { document: next }, command]);
        } else {
            if let Err(error) = next.validate() {
                self.status = error.to_string();
                return;
            }
            self.replace_project(next);
        }
    }

    pub(super) fn toggle_mask_property_key(&mut self,layer_id:&str,index:usize,leaf:&str){
        if !self.mask_edit_guard("key")||!self.flush_fields(){return;}
        match super::workspace::timeline_mask_key_commands(self.session.document(),layer_id,index,leaf,self.time()){
            Ok(commands)=>self.apply(commands),Err(error)=>self.status=error.to_string(),
        }
    }

    fn mask_key_controls(&mut self, ui: &mut egui::Ui, layer: &Layer, index: usize, leaf: &str) {
        let snapshot = self.session.snapshot();
        let property = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|candidate| candidate.id == layer.id)
            .and_then(|candidate| candidate.masks.get(index))
            .and_then(|mask| mask.id.as_deref())
            .map(|id| aetherflow_headless::mask_animation::property(id, leaf));
        let track = property.as_ref().and_then(|property| {
            layer
                .tracks
                .iter()
                .find(|track| &track.property == property)
        });
        let now = self.time();
        let previous = track.and_then(|track| {
            track
                .keys
                .iter()
                .rev()
                .find(|key| key.time.compare(now).is_lt())
                .map(|key| key.time)
        });
        let next = track.and_then(|track| {
            track
                .keys
                .iter()
                .find(|key| key.time.compare(now).is_gt())
                .map(|key| key.time)
        });
        let here =
            track.is_some_and(|track| track.keys.iter().any(|key| key.time.compare(now).is_eq()));
        let previous_label = format!("Previous {leaf} keyframe");
        let next_label = format!("Next {leaf} keyframe");
        let toggle_label = format!("{} {leaf} keyframe", if here { "Remove" } else { "Add" });
        let [prev, key, last] = icons::animation_controls(
            ui,
            icons::keyframe_icon(here),
            &toggle_label,
            Some([
                (previous.is_some(), &previous_label),
                (next.is_some(), &next_label),
            ]),
        );
        if key.clicked() {
            self.toggle_mask_property_key(&layer.id, index, leaf);
        }
        if let Some(time) = previous
            .filter(|_| prev.clicked())
            .or_else(|| next.filter(|_| last.clicked()))
        {
            self.frame =
                (time.seconds() * snapshot.document.composition().fps.seconds()).round() as i64;
            self.playing = false;
        }
    }

    pub(super) fn mask_edit_guard(&mut self, action: &str) -> bool {
        if self.alpha.gesture.is_some()
            || self.pen.drawing
            || self.pen.point_drag.is_some()
            || self.pen.marquee.is_some()
            || self.pen.drag.is_some()
        {
            self.status =
                format!("Finish the active path gesture before you {action} mask properties");
            return false;
        }
        let Some((target_id, target_index)) = self.pen.target.as_ref() else {
            return true;
        };
        let snapshot = self.session.snapshot();
        if self.pen.session != snapshot.session_id || self.pen.revision != snapshot.revision {
            self.status = format!("Mask {action} cancelled because the point target is stale");
            return false;
        }
        let Some(layer) = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| &layer.id == target_id)
        else {
            self.status = format!("Mask {action} cancelled because the point target is missing");
            return false;
        };
        let source_points = if let Some(index) = target_index {
            let target_mask = self
                .pen
                .mask_target_id
                .as_deref()
                .and_then(|id| {
                    layer
                        .masks
                        .iter()
                        .position(|mask| mask.id.as_deref() == Some(id))
                })
                .unwrap_or(*index);
            aetherflow_headless::mask_animation::evaluated_masks(
                layer,
                self.pen.mask_sample_time.unwrap_or_else(|| self.time()),
            )
            .ok()
            .and_then(|masks| {
                masks
                    .get(target_mask)
                    .and_then(|mask| super::pen::shape_editor_points(&mask.shape))
            })
        } else if layer.path_style.is_some() {
            layer
                .source
                .as_ref()
                .and_then(|source| {
                    snapshot
                        .document
                        .assets
                        .iter()
                        .find(|asset| &asset.id == source)
                })
                .and_then(|asset| asset.path_geometry.as_ref())
                .map(|path| path.points.clone())
        } else {
            layer
                .shape
                .as_ref()
                .and_then(super::pen::shape_editor_points)
        };
        if source_points.as_deref() != Some(self.pen.points.as_slice()) {
            self.status =
                format!("Mask {action} cancelled because the point draft has unsaved edits");
            return false;
        }
        true
    }

    pub(super) fn edit_mask_stack(
        &mut self,
        layer_id: &str,
        expected_masks: &[aetherflow_headless::document::Mask],
        index: usize,
        duplicate: bool,
        expected_session: u64,
        expected_revision: u64,
    ) {
        let action = if duplicate { "duplicate" } else { "remove" };
        if self.alpha.gesture.is_some()
            || self.pen.drawing
            || self.pen.point_drag.is_some()
            || self.pen.marquee.is_some()
            || self.pen.drag.is_some()
            || self.inspector_field_dirty
        {
            self.status = format!("Finish the current edit before you {action} masks");
            return;
        }
        if self.session.snapshot().session_id != expected_session
            || self.session.revision() != expected_revision
        {
            self.status = format!("Mask {action} cancelled because the document changed");
            return;
        }
        if !self.flush_fields() {
            return;
        }
        let snapshot = self.session.snapshot();
        if snapshot.session_id != expected_session || snapshot.revision != expected_revision {
            self.status = format!("Mask {action} cancelled because the document changed");
            return;
        }
        let Some(layer) = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
        else {
            self.status = "Mask layer is missing".into();
            return;
        };
        if layer.scene_3d {
            self.status = "Masks cannot be duplicated or removed on 3D layers".into();
            return;
        }
        if layer.masks != expected_masks || index >= layer.masks.len() {
            self.status = format!("Mask {action} cancelled because the stack changed");
            return;
        }
        if duplicate && layer.masks.len() >= 32 {
            self.status = "Mask limit is 32".into();
            return;
        }

        let active_target = self.pen.target.clone();
        if let Some((target_layer_id, target_mask_index)) = active_target.as_ref() {
            if self.pen.session != expected_session || self.pen.revision != expected_revision {
                self.status = format!("Mask {action} cancelled because the point target is stale");
                return;
            }
            let Some(target_layer) = snapshot
                .document
                .composition()
                .layers
                .iter()
                .find(|candidate| &candidate.id == target_layer_id)
            else {
                self.status =
                    format!("Mask {action} cancelled because the point target is missing");
                return;
            };
            let points = if let Some(target_index) = target_mask_index {
                let resolved_index = self
                    .pen
                    .mask_target_id
                    .as_deref()
                    .and_then(|id| {
                        target_layer
                            .masks
                            .iter()
                            .position(|mask| mask.id.as_deref() == Some(id))
                    })
                    .unwrap_or(*target_index);
                aetherflow_headless::mask_animation::evaluated_masks(
                    target_layer,
                    self.pen.mask_sample_time.unwrap_or_else(|| self.time()),
                )
                .ok()
                .and_then(|masks| {
                    masks
                        .get(resolved_index)
                        .and_then(|mask| super::pen::shape_editor_points(&mask.shape))
                })
            } else {
                target_layer
                    .source
                    .as_ref()
                    .and_then(|source| {
                        snapshot
                            .document
                            .assets
                            .iter()
                            .find(|asset| &asset.id == source)
                    })
                    .and_then(|asset| asset.path_geometry.as_ref())
                    .map(|path| path.points.clone())
                    .or_else(|| {
                        target_layer
                            .shape
                            .as_ref()
                            .and_then(super::pen::shape_editor_points)
                    })
            };
            let Some(points) = points else {
                self.status =
                    format!("Mask {action} cancelled because the point draft is unavailable");
                return;
            };
            if self.pen.points != points {
                self.status =
                    format!("Mask {action} cancelled because the point draft has unsaved edits");
                return;
            }
        }

        let mut next = snapshot.document.clone();
        let next_masks = {
            let Some(next_layer) = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
            else {
                self.status = "Mask layer is missing".into();
                return;
            };
            if !duplicate {
                if let Err(error) = aetherflow_headless::mask_animation::ensure_all_ids(next_layer)
                {
                    self.status = error.to_string();
                    return;
                }
            }
            let action_result = if duplicate {
                aetherflow_headless::mask_animation::duplicate(next_layer, index).map(|_| ())
            } else {
                aetherflow_headless::mask_animation::remove(next_layer, index).map(|_| ())
            };
            if let Err(error) = action_result {
                self.status = error.to_string();
                return;
            }
            next_layer.masks.clone()
        };
        editor::feature(
            &mut next,
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
        );
        if let Err(error) = next.validate() {
            self.status = error.to_string();
            return;
        }
        self.replace_project(next);
        let accepted = self.session.snapshot();
        let accepted_masks = accepted
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .map(|layer| &layer.masks);
        if accepted.session_id != expected_session
            || accepted.revision <= expected_revision
            || accepted_masks != Some(&next_masks)
        {
            return;
        }
        let revision = accepted.revision;
        if duplicate {
            self.select_layer(layer_id);
            if let Some(layer) = self
                .session
                .snapshot()
                .document
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .cloned()
            {
                self.edit_pen_path(&layer, Some(index + 1));
                self.pen.mask_target_suppressed = None;
                self.pen.mask_reorder_guard =
                    Some((layer_id.to_owned(), expected_session, revision));
            }
            return;
        }
        if let Some((target_layer_id, target_index)) = active_target {
            if target_layer_id == layer_id {
                if let Some(target_index) = target_index {
                    if target_index == index {
                        self.pen.target = None;
                        self.pen.points.clear();
                        self.pen.selected = None;
                        self.pen.vertices.clear();
                        self.pen.mask_target_suppressed =
                            Some((layer_id.to_owned(), expected_session));
                        self.pen.mask_reorder_guard = None;
                        self.pen.session = expected_session;
                        self.pen.revision = revision;
                    } else {
                        let mapped = if target_index > index {
                            target_index - 1
                        } else {
                            target_index
                        };
                        self.pen.target = Some((layer_id.to_owned(), Some(mapped)));
                        self.pen.mask_target_id =
                            next_masks.get(mapped).and_then(|mask| mask.id.clone());
                        self.pen.session = expected_session;
                        self.pen.revision = revision;
                        self.pen.mask_reorder_guard =
                            Some((layer_id.to_owned(), expected_session, revision));
                    }
                } else {
                    self.pen.session = expected_session;
                    self.pen.revision = revision;
                }
            } else {
                self.pen.session = expected_session;
                self.pen.revision = revision;
                self.pen.mask_reorder_guard = Some((target_layer_id, expected_session, revision));
            }
        }
    }

    pub(super) fn reorder_mask_stack(
        &mut self,
        layer_id: &str,
        masks: Vec<aetherflow_headless::document::Mask>,
        from: usize,
        to: usize,
        expected_revision: u64,
    ) {
        if from == to {
            return;
        }
        if self.alpha.gesture.is_some()
            || self.pen.drawing
            || self.pen.point_drag.is_some()
            || self.pen.marquee.is_some()
            || self.pen.drag.is_some()
            || self.inspector_field_dirty
        {
            self.status = "Finish the current edit before reordering masks".into();
            return;
        }
        if expected_revision != self.session.revision() {
            self.status = "Mask reorder cancelled because the document changed".into();
            return;
        }
        let snapshot = self.session.snapshot();
        let Some(layer) = snapshot
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
        else {
            self.status = "Mask layer is missing".into();
            return;
        };
        if layer.scene_3d {
            self.status = "Masks cannot be reordered on 3D layers".into();
            return;
        }
        if masks.len() != layer.masks.len() || from >= masks.len() || to >= masks.len() {
            self.status = "Mask reorder cancelled because the stack changed".into();
            return;
        }
        if masks != layer.masks {
            self.status = "Mask reorder cancelled because mask values changed".into();
            return;
        }

        let target_mask = match self.pen.target.as_ref() {
            Some((target, Some(index))) if target == layer_id => Some(*index),
            _ => None,
        };
        let target_on_layer = self
            .pen
            .target
            .as_ref()
            .is_some_and(|(target, _)| target == layer_id);
        let unrelated_target_is_current = !target_on_layer
            && self.pen.target.is_some()
            && self.pen.session == snapshot.session_id
            && self.pen.revision == expected_revision;
        if target_on_layer {
            if self.pen.session != snapshot.session_id
                || self.pen.revision != expected_revision
                || self
                    .pen
                    .target
                    .as_ref()
                    .is_some_and(|(_, index)| index.is_some_and(|index| index >= layer.masks.len()))
            {
                self.status = "Mask reorder cancelled because the point target is stale".into();
                return;
            }
            if let Some(index) = target_mask {
                let expected_masks_at_time = aetherflow_headless::mask_animation::evaluated_masks(
                    layer,
                    self.pen.mask_sample_time.unwrap_or_else(|| self.time()),
                )
                .ok();
                let target_index = self
                    .pen
                    .mask_target_id
                    .as_deref()
                    .and_then(|id| {
                        layer
                            .masks
                            .iter()
                            .position(|mask| mask.id.as_deref() == Some(id))
                    })
                    .unwrap_or(index);
                let Some(expected_points) = expected_masks_at_time
                    .as_ref()
                    .and_then(|masks| masks.get(target_index))
                    .and_then(|mask| super::pen::shape_editor_points(&mask.shape))
                else {
                    self.status =
                        "Mask reorder cancelled because its point draft is unavailable".into();
                    return;
                };
                if self.pen.points != expected_points {
                    self.status =
                        "Mask reorder cancelled because the point draft has unsaved edits".into();
                    return;
                }
            } else if self
                .pen
                .target
                .as_ref()
                .is_some_and(|(_, index)| index.is_none())
            {
                let expected_points = layer
                    .source
                    .as_ref()
                    .and_then(|source| {
                        snapshot
                            .document
                            .assets
                            .iter()
                            .find(|asset| &asset.id == source)
                    })
                    .and_then(|asset| asset.path_geometry.as_ref())
                    .map(|path| path.points.as_slice())
                    .or_else(|| {
                        layer
                            .shape
                            .as_ref()
                            .filter(|shape| shape.kind == "bezier")
                            .map(|shape| shape.points.as_slice())
                    });
                if expected_points != Some(self.pen.points.as_slice()) {
                    self.status =
                        "Mask reorder cancelled because the point draft has unsaved edits".into();
                    return;
                }
            }
        }

        let mut next = snapshot.document.clone();
        let expected_masks = {
            let Some(next_layer) = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == layer_id)
            else {
                self.status = "Mask layer is missing".into();
                return;
            };
            if let Err(error) = aetherflow_headless::mask_animation::ensure_all_ids(next_layer) {
                self.status = error.to_string();
                return;
            }
            let mut identified_masks = next_layer.masks.clone();
            let moved = identified_masks.remove(from);
            identified_masks.insert(to, moved);
            next_layer.masks = identified_masks;
            next_layer.masks.clone()
        };
        editor::feature(
            &mut next,
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
        );
        if let Err(error) = next.validate() {
            self.status = error.to_string();
            return;
        }
        let revision_before_replace = self.session.revision();
        let document_changed = next != snapshot.document;
        if document_changed {
            self.replace_project(next);
        }
        let accepted = self.session.snapshot();
        let accepted_masks = accepted
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .map(|layer| &layer.masks);
        if accepted.session_id != snapshot.session_id
            || accepted_masks != Some(&expected_masks)
            || (document_changed && accepted.revision == revision_before_replace)
        {
            return;
        }
        let new_revision = accepted.revision;
        let current_session = accepted.session_id;
        if let Some(index) = target_mask {
            let mapped = mask_index_after_move(index, from, to);
            self.pen.target = Some((layer_id.to_owned(), Some(mapped)));
            self.pen.mask_target_id = accepted_masks
                .and_then(|masks| masks.get(mapped))
                .and_then(|mask| mask.id.clone());
            self.pen.session = current_session;
            self.pen.revision = new_revision;
            self.pen.mask_reorder_guard =
                Some((layer_id.to_owned(), current_session, new_revision));
        } else if target_on_layer {
            self.pen.session = current_session;
            self.pen.revision = new_revision;
        } else if unrelated_target_is_current && new_revision != revision_before_replace {
            // The only change was a known mask permutation on another layer;
            // keep this clean target and its selection instead of forcing a
            // same-index reload on the next point-editor frame.
            self.pen.session = current_session;
            self.pen.revision = new_revision;
            if let Some((guard_layer, guard_session, guard_revision)) =
                self.pen.mask_reorder_guard.clone()
            {
                if guard_session == current_session && guard_revision == revision_before_replace {
                    self.pen.mask_reorder_guard = Some((guard_layer, guard_session, new_revision));
                }
            }
        }
        if new_revision == revision_before_replace && target_mask.is_some() {
            self.status = "Identical masks: point selection moved; stack order is unchanged".into();
        }
    }
    fn item_video_rate(&mut self, ctx: &egui::Context, path: Option<&str>) -> Option<Time> {
        let path = path?;
        if self
            .alpha
            .item_video_clock
            .as_ref()
            .is_none_or(|clock| clock.path != path)
        {
            let (tx, rx) = mpsc::sync_channel(1);
            let source = path.to_owned();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(probe_item_frame_rate(source));
                repaint.request_repaint();
            });
            self.alpha.item_video_clock = Some(ItemVideoClock {
                path: path.to_owned(),
                rate: None,
                pending: Some(rx),
            });
        }
        let clock = self.alpha.item_video_clock.as_mut().unwrap();
        if let Some(pending) = &clock.pending {
            match pending.try_recv() {
                Ok(rate) => {
                    clock.rate = Some(rate.unwrap_or(ITEM_DEFAULT_FPS));
                    clock.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    clock.rate = Some(ITEM_DEFAULT_FPS);
                    clock.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        clock.rate
    }

    pub(super) fn item_source_range(&self, doc: &Document, source: &str) -> Option<(Time, Time)> {
        if self.alpha.item_marks_session != Some(self.session.session_id()) {
            return None;
        }
        let marks = self.alpha.item_marks.get(source)?;
        let (default_fps, duration) = item_source_clock(
            doc.assets.iter().find(|asset| asset.id == source),
            doc.compositions.iter().find(|comp| comp.id == source),
        )?;
        let fps = marks.fps.unwrap_or(default_fps);
        let last = item_last_frame(fps, duration);
        let (first, out) = marks.range(last);
        let begin =
            Time::wide(i128::from(first) * i128::from(fps.den), i128::from(fps.num)).ok()?;
        let end = if out == last {
            duration
        } else {
            Time::wide(
                i128::from(out + 1) * i128::from(fps.den),
                i128::from(fps.num),
            )
            .ok()?
        };
        Some((begin, end))
    }

    pub(super) fn viewer_clip_tools(&mut self, ui: &mut egui::Ui, source: &str, bounds: ViewerTransportRange, rate: Time) {
        let mark_rate = self.alpha.item_marks.get(source).and_then(|marks| marks.fps).unwrap_or(rate);

                    ui.separator();
                    if icons::button(ui, icons::Icon::MarkIn, self.alpha.item_marks.get(source).is_some_and(|marks| marks.first.is_some()), "Mark In at playhead").clicked() {
                        self.alpha.item_play_next = None;
                        let marks = self.alpha.item_marks.entry(source.into()).or_default();
                        marks.fps = Some(mark_rate);
                        marks.mark_in(bounds.source_mark(self.alpha.item_frame, rate, mark_rate));
                    }
                    if icons::button(ui, icons::Icon::MarkOut, self.alpha.item_marks.get(source).is_some_and(|marks| marks.last.is_some()), "Mark Out at playhead (inclusive)").clicked() {
                        self.alpha.item_play_next = None;
                        let marks = self.alpha.item_marks.entry(source.into()).or_default();
                        marks.fps = Some(mark_rate);
                        marks.mark_out(bounds.source_mark(self.alpha.item_frame, rate, mark_rate));
                    }
                    if ui
                        .add_enabled(
                            self.alpha.item_marks.contains_key(source),
                            egui::Button::new("Clear").small(),
                        )
                        .on_hover_text("Clear source marks")
                        .clicked()
                    {
                        self.alpha.item_marks.remove(source);
                    }
                    let drag = ui
                        .add(
                            egui::Button::new("Insert clip")
                                .small()
                                .sense(egui::Sense::click_and_drag()),
                        )
                        .on_hover_text(
                            "Click to insert at the composition playhead, or drag to the Timeline or Composition viewer.",
                        );
                    if drag.drag_stopped() {
                        if let Some(point) = drag.interact_pointer_pos().or_else(|| ui.input(|input| input.pointer.latest_pos())) {
                            let doc = self.session.snapshot().document;
                            if !self.dialog_open() && self.timeline_drop.contains(point)
                                && self
                                    .ux
                                    .timeline_layer
                                    .is_none_or(|layer| ui.ctx().layer_id_at(point) == Some(layer))
                            {
                                let frame = self.project_drop_frame(point, &doc);
                                self.insert_source_clip(source, frame, None);
                            } else {
                                self.alpha.item_canvas_drop = Some((source.to_owned(), point));
                            }
                        }
                    }
                    if drag.clicked() { self.insert_source_clip(source, self.frame, None); }

    }

    pub(super) fn item_viewer_under_pointer(&self, ctx: &egui::Context) -> bool {
        (self.alpha.item_view
            || self.ux.split_item
            || self.alpha.item_window
            || self.ux.panel_regions.contains_key("Item viewer"))
            && self.alpha.item_playback_view.is_some_and(|(rect, layer)| {
                ctx.pointer_hover_pos()
                    .is_some_and(|pos| rect.contains(pos) && ctx.layer_id_at(pos) == Some(layer))
            })
    }

    pub(super) fn queue_hand_item_tap(&mut self) {
        self.alpha.item_playback_space=true;
    }
    pub(super) fn route_item_playback_space(&mut self, ctx: &egui::Context) -> bool {
        if self.authoring.live_layer.is_some() || !self.item_viewer_under_pointer(ctx) {
            return false;
        }
        if !self.dialog_open() && !ctx.text_edit_focused() && !egui::Popup::is_any_open(ctx) {
            self.alpha.item_playback_space |= super::transport::consume_playback_space(ctx);
            if self.alpha.item_playback_space {
                ctx.request_repaint();
            }
        }
        true
    }

    fn item_transport(
        &mut self,
        ui: &mut egui::Ui,
        source: &str,
        last: i64,
        rate: Time,
        timecode: bool,
        video_playback: bool,
    ) {
        self.viewer_transport(
            ui, source, ViewerTransportRange { first: 0, last, source_origin: Time { num: 0, den: 1 } },
            rate, timecode, video_playback, false, true, false, false, &[],
        );
    }

    pub(super) fn mark_roto_viewer_playback_target(&mut self, ui: &egui::Ui) {
        self.alpha.item_playback_view = Some((
            ui.available_rect_before_wrap().intersect(ui.clip_rect()), ui.layer_id(),
        ));
    }

    pub(super) fn pause_roto_viewer(&mut self) {
        self.alpha.item_play_next = None;
    }

    #[cfg(test)]
    pub(super) fn set_roto_playback_for_test(&mut self) {
        self.alpha.item_play_next = Some(std::time::Instant::now());
    }

    pub(super) fn roto_viewer_is_playing(&self) -> bool {
        self.alpha.item_play_next.is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn viewer_transport(
        &mut self, ui: &mut egui::Ui, source: &str, bounds: ViewerTransportRange, rate: Time,
        timecode: bool, video_playback: bool, follow_composition: bool, can_advance: bool, matte_playback: bool, pinned_controls: bool,
        cached: &[i64],
    ) -> Option<Rect> {
        let ViewerTransportRange { first, last, .. } = bounds;
        let mark_rate = self.alpha.item_marks.get(source).and_then(|marks| marks.fps).unwrap_or(rate);
        let fps = rate.seconds();
        let now = std::time::Instant::now();
        self.alpha.item_frame = self.alpha.item_frame.clamp(first, last);
        if let Some(deadline) = self.alpha.item_play_next {
            if now >= deadline && self.alpha.item_pending.is_none() && can_advance {
                if let Some(next) = viewer_transport_next(self.alpha.item_frame, last, can_advance) {
                    self.alpha.item_frame = next;
                    self.alpha.item_play_next = Some(now + Duration::from_secs_f64(1. / fps));
                } else {
                    self.alpha.item_play_next = None;
                }
            }
            if let Some(deadline) = self.alpha.item_play_next {
                ui.ctx().request_repaint_after(
                    deadline
                        .saturating_duration_since(now)
                        .max(Duration::from_millis(5)),
                );
            }
        }
        let _ = (timecode, pinned_controls);
        let chrome = super::transport::viewer_chrome(ui);
        let mut right = super::transport::chrome_cell(ui, "viewer-playback", chrome.right, false);
        {
            let ui = &mut right;
                    let playing = self.alpha.item_play_next.is_some() || follow_composition;
                    let action = ui.add_enabled_ui(video_playback && (matte_playback || last > first), |ui| {
                        super::transport::viewer_playback_buttons(ui, playing, if playing { "Pause source" } else if matte_playback { "Process mattes (Space)" } else { "Play source (Space)" })
                    }).inner;
                    let space = std::mem::take(&mut self.alpha.item_playback_space) && video_playback && (matte_playback || last > first);
                    if let Some(action) = action.or(space.then_some(2)) {
                        if follow_composition {
                            self.playing = false;
                            self.cache_intent = preview::CacheIntent::Idle;
                        }
                        match action {
                            2 => {
                                if !matte_playback && !playing && self.alpha.item_frame >= last {
                                    self.alpha.item_frame = first;
                                }
                                self.alpha.item_play_next = (!playing).then_some(now + Duration::from_secs_f64(1. / fps));
                                ui.ctx().request_repaint();
                            }
                            action => {
                                self.alpha.item_play_next = None;
                                self.alpha.item_frame = match action {
                                    0 => first,
                                    1 => (self.alpha.item_frame - 1).max(first),
                                    3 => (self.alpha.item_frame + 1).min(last),
                                    _ => last,
                                };
                            }
                        }
                    }
        }
        let mut clock = super::transport::chrome_cell(ui, "viewer-clock", chrome.clock, false);
        let _ = super::transport::viewer_clock(&mut clock, self.alpha.item_frame, fps);
        if last>first || matte_playback {
            let marks=self.alpha.item_marks.get(source).copied().unwrap_or_default();
            let (a,b)=marks.range(bounds.source_mark(last,rate,mark_rate));
            let first_mark=marks.first.map_or(first,|_|bounds.viewer_mark(a,rate,mark_rate));
            let last_mark=marks.last.map_or(last,|_|bounds.viewer_mark(b,rate,mark_rate));
            let mut range=super::transport::chrome_cell(ui,"viewer-range",chrome.range,true);
            super::transport::viewer_range(&mut range,first_mark,last_mark,fps);
        }
        let mut left = super::transport::chrome_cell(ui, "viewer-tools", chrome.left, false);
        if !matte_playback {
            super::transport::inline_viewer_tools(&mut left, |ui| {
                let nav = if pinned_controls {
                    self.active_tracking_navigation().expect("tracking viewer")
                } else { &mut self.alpha.item_navigation };
                if icons::button(ui, icons::Icon::Fit, false, "Fit image").clicked() {
                    *nav = Default::default();
                }
                ui.add_sized([48., 21.], icons::Number::new(&mut nav.zoom).fixed_width(44.).range(0.1..=8.).suffix("×"))
                    .on_hover_text("Viewer zoom");
                super::transport::source_display_buttons(ui, &mut self.authoring.guides.rulers, &mut self.pen.thirds);
                let bg=view_navigation::source_background(self.session.document(),Some(source));
                view_navigation::backdrop_button(ui,&mut self.viewer_checker,bg);
                if !pinned_controls && !self.session.document().assets.iter().any(|a|a.id==source&&a.kind=="audio"){item_channel_tools(ui,&mut self.alpha.item_channel);}
                if last>first {self.viewer_clip_tools(ui, source, bounds, rate);}
            });
        }
        let tool_rect = matte_playback.then(|| Rect::from_min_max(
            egui::pos2(left.cursor().left().max(chrome.left.left()).min(chrome.left.right()), chrome.left.top()), chrome.left.max));
        let mut scrub = super::transport::chrome_cell(ui, "viewer-ruler", chrome.ruler, false);
        {
            let ui = &mut scrub;
                let marks = self.alpha.item_marks.get(source).copied().unwrap_or_default();
                let mut range = (
                    marks.first.map_or(first, |mark| bounds.viewer_mark(mark, rate, mark_rate)),
                    marks.last.map_or(last, |mark| bounds.viewer_mark(mark, rate, mark_rate)),
                );
                let before = range;
                if scrub_strip_with_range(
                    ui,
                    &mut self.alpha.item_frame,
                    last,
                    fps,
                    timecode,
                    false,
                    cached,
                    Some(&mut range),
                ) {
                    self.alpha.item_play_next = None;
                    if follow_composition {
                        self.playing = false;
                        self.cache_intent = preview::CacheIntent::Idle;
                    }
                }
                self.alpha.item_frame = self.alpha.item_frame.clamp(first, last);
                range = (range.0.clamp(first, last), range.1.clamp(first, last));
                if before != range {
                    let marks = self.alpha.item_marks.entry(source.to_owned()).or_default();
                    marks.fps = Some(mark_rate);
                    if before.0 != range.0 {
                        marks.mark_in(bounds.source_mark(range.0, rate, mark_rate));
                    } else {
                        marks.mark_out(bounds.source_mark(range.1, rate, mark_rate));
                    }
                }
        }
        ui.shrink_clip_rect(chrome.content);
        tool_rect.filter(|rect| rect.width() > 0.)
    }

    pub(super) fn item_viewer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.alpha.item_playback_view = None;
        if self.tracking_item_view(ui, ctx) {
            return;
        }
        if self.roto_layer_view(ui, ctx) {
            return;
        }
        self.end_roto_viewer_transport();
        let node_rect=ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if self.workflow_node_item_viewer(ui,self.alpha.item_playback_space){
            self.alpha.item_play_next=None;
            self.alpha.item_playback_space=false;
            self.alpha.item_playback_view=Some((node_rect,ui.layer_id()));
            return;
        }
        self.alpha.item_playback_view = Some((
            ui.available_rect_before_wrap().intersect(ui.clip_rect()),
            ui.layer_id(),
        ));
        let snap = self.session.snapshot();
        let id = self.project_selection.clone();
        if self.alpha.item_pending_key.as_ref().is_some_and(|pending| {
            pending.0 != id || pending.2 != snap.revision || pending.3 != snap.session_id
        }) {
            if let Some(cancel) = &self.alpha.item_cancel {
                cancel.store(true, std::sync::atomic::Ordering::Release);
            }
            self.alpha.item_pending = None;
            self.alpha.item_pending_key = None;
            self.alpha.item_cancel = None;
        }
        let asset = snap.document.assets.iter().find(|a| a.id == id).cloned();
        let comp = snap
            .document
            .compositions
            .iter()
            .find(|c| c.id == id)
            .cloned();
        if asset.is_none() && comp.is_none() {
            self.alpha.item_play_next = None;
            ui.label("Select a Project item to inspect its source.");
            return;
        }
        if asset.as_ref().is_some_and(|a| a.kind == "null") {
            ui.strong(&asset.as_ref().unwrap().name);
            ui.label("Null · non-rendering transform helper");
            ui.small("Add this item to a composition, then use its transform or parent other layers to it.");
            return;
        }
        if self.alpha.item_marks_session != Some(snap.session_id) {
            self.alpha.item_marks.clear();
            self.alpha.item_marks_session = Some(snap.session_id);
        }
        let transport_source = (snap.session_id, id.clone());
        if self.alpha.item_transport_source.as_ref() != Some(&transport_source) {
            self.alpha.item_transport_source = Some(transport_source);
            self.alpha.item_play_next = None;
            self.alpha.item_navigation = Default::default();
            self.alpha.item_orbit.reset_camera();
            self.alpha.item_channel=Default::default();
        }
        let display_background=view_navigation::source_background(&snap.document,Some(&id));
        let mesh=asset.as_ref().is_some_and(|a|a.kind=="mesh");
        let video_path = asset
            .as_ref()
            .filter(|asset| asset.kind == "video")
            .and_then(|asset| asset.path.as_deref());
        let probed_rate = self.item_video_rate(ctx, video_path);
        let rate_pending = video_path.is_some() && probed_rate.is_none();
        let clock = item_source_clock(asset.as_ref(), comp.as_ref());
        let duration = clock.map_or(1., |(_, duration)| duration.seconds());
        let label = asset
            .as_ref()
            .map_or_else(|| comp.as_ref().unwrap().name.as_str(), |a| a.name.as_str());
        ui.label(label);
        let mut rate = ITEM_DEFAULT_FPS;
        if mesh{
            self.alpha.item_frame=0;self.alpha.item_play_next=None;
            let chrome=super::transport::viewer_chrome(ui);
            let mut tools=super::transport::chrome_cell(ui,"item-mesh-tools",chrome.left,false);
            super::transport::inline_viewer_tools(&mut tools,|ui|{
                if icons::viewer_tool_button(ui,icons::Icon::Fit,false,"Reset orbit and zoom").clicked(){self.alpha.item_orbit.reset_camera();}
                ui.selectable_value(&mut self.alpha.item_orbit.shaded,true,"Shaded");
                ui.selectable_value(&mut self.alpha.item_orbit.shaded,false,"Layout").on_hover_text("Neutral geometric layout shading; certified closed relief retained");
                if icons::button(ui,icons::Icon::WireSphere,self.alpha.item_orbit.wireframe,"Actual visible native topology · viewport inspection").clicked(){self.alpha.item_orbit.wireframe=!self.alpha.item_orbit.wireframe;}
                item_channel_tools(ui,&mut self.alpha.item_channel);
                if self.alpha.item_orbit.shaded{
                    self.alpha.item_orbit.light_control(ui);
                }
                ui.small("Drag to orbit · Scroll to dolly");
                view_navigation::backdrop_button(ui,&mut self.viewer_checker,display_background);
            });
            ui.shrink_clip_rect(chrome.content);
            if self.alpha.item_orbit.interact(ui,chrome.content){ctx.request_repaint();}
        }else if rate_pending {
            ui.small("Reading source frame rate…");
            self.alpha.item_frame = 0;
            self.item_transport(ui, &id, 0, rate, false, false);
        } else if let Some((fps, duration)) = clock {
            rate = self
                .alpha
                .item_marks
                .get(&id)
                .and_then(|marks| marks.fps)
                .or(probed_rate)
                .unwrap_or(fps);
            self.item_transport(
                ui,
                &id,
                item_last_frame(rate, duration),
                rate,
                project_properties::timecode(&snap.document),
                asset.as_ref().is_none_or(|asset| asset.kind != "audio"),
            );
        } else {
            self.alpha.item_frame = 0;
            self.alpha.item_play_next = None;
            self.item_transport(ui, &id, 0, rate, false, false);
        }
        if let Some(a) = &asset {
            ui.small(format!(
                "{} · {} × {} · {:.3} s",
                a.kind, a.size[0], a.size[1], duration
            ));
            if a.kind == "audio" {
                ui.label(
                    "Audio source · add an instance to a composition for playback and mixing.",
                );
                return;
            }
        }
        let source_size = if mesh{Some(egui::vec2(512.,512.))}else{comp
            .as_ref()
            .map(|comp| egui::vec2(comp.width as f32, comp.height as f32))
            .or_else(|| {
                asset
                    .as_ref()
                    .map(|asset| egui::vec2(asset.size[0] as f32, asset.size[1] as f32))
            })
            .filter(|size| size.x > 0. && size.y > 0.)};
        let orbit=mesh.then_some(self.alpha.item_orbit);
        let source_identity = item_source_identity_at(
            &snap.document,
            asset.as_ref(),
            comp.as_ref(),
            self.alpha.item_frame,
            rate,
        );
        let channel=self.alpha.item_channel;
        let key = (
            id.clone(),
            self.alpha.item_frame,
            snap.revision,
            snap.session_id,
            format!("{source_identity}{}{}",if channel==aetherflow_headless::gpu_display::DisplayChannel::Rgb{String::new()}else{format!("|display-channel:{}",channel.label())},orbit.map(ItemOrbit::key).unwrap_or_default()),
        );
        if self
            .alpha
            .item_pending_key
            .as_ref()
            .is_some_and(|pending| pending != &key && !mesh)
        {
            if let Some(cancel) = &self.alpha.item_cancel {
                cancel.store(true, std::sync::atomic::Ordering::Release);
            }
            self.alpha.item_pending = None;
            self.alpha.item_pending_key = None;
            self.alpha.item_cancel = None;
        }
        if let Some(rx) = &self.alpha.item_pending {
            match rx.try_recv() {
                Ok((result_key, result)) => {
                    self.alpha.item_pending = None;
                    self.alpha.item_pending_key = None;
                    self.alpha.item_cancel = None;
                    let same_inspection=mesh && result_key.0==key.0 && result_key.2==key.2 && result_key.3==key.3 && result_key.4.split("|orbit:").next()==key.4.split("|orbit:").next();
                    // Present each completed current-source pose while the
                    // newest camera request is queued. No GPU-worker stampede
                    // and no obsolete source/session can win.
                    if (result_key == key || same_inspection && result.is_ok()) && self.gpu_device_lost.is_none() {
                        self.alpha.item_texture = None;
                        self.alpha.item_error = None;
                        match result {
                            Ok(display) => match self.present_item_gpu_preview(display) {
                                Ok(texture) => {
                                    self.alpha.item_texture = Some(texture);
                                    self.alpha.item_key = Some(result_key.clone());
                                }
                                Err(error) => {
                                    self.alpha.item_error = Some(error);
                                    self.alpha.item_key = Some(result_key.clone());
                                }
                            },
                            Err(e) => {
                                self.alpha.item_error = Some(e);
                                self.alpha.item_key = Some(result_key.clone());
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.alpha.item_pending = None;
                    self.alpha.item_pending_key = None;
                    self.alpha.item_cancel = None;
                }
                Err(_) => {
                    ctx.request_repaint_after(Duration::from_millis(30));
                }
            }
        }
        if self.gpu_device_lost.is_none()
            && self.alpha.item_key.as_ref() != Some(&key)
            && self.alpha.item_pending.is_none()
        {
            let (tx, rx) = mpsc::sync_channel(1);
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            self.alpha.item_cancel = Some(cancel.clone());
            self.alpha.item_pending_key = Some(key.clone());
            self.alpha.item_pending = Some(rx);
            let d = snap.document;
            let frame = key.1;
            let expected_key = key.clone();
            let cancel = cancel.clone();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let cancelled = || cancel.load(std::sync::atomic::Ordering::Acquire);
                let result =
                    item_gpu_preview_at_orbit(d, asset, comp, frame, rate, &source_identity,orbit,channel,&cancelled);
                let _ = tx.send((expected_key, result));
                repaint.request_repaint();
            });
        }
        let render_viewport=ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if self
            .alpha
            .item_key
            .as_ref()
            .is_some_and(|k| k.0 == key.0 && k.3 == key.3)
        {
            if let Some(error) = &self.alpha.item_error {
                ui.label(error);
            }
            if let (Some(texture), Some(display)) =
                (self.alpha.item_texture, self.native_item_preview.as_ref())
            {
                let size = source_size.unwrap_or_else(|| {
                    egui::vec2(
                        display.output.width() as f32,
                        display.output.height() as f32,
                    )
                });
                if mesh {let viewport=ui.available_rect_before_wrap().intersect(ui.clip_rect());let extent=viewport.width().min(viewport.height()).max(0.);let image=Rect::from_center_size(viewport.center(),Vec2::splat(extent));ui.painter().rect_filled(viewport,0.,Color32::from_gray(16));view_navigation::paint_backdrop(ui.painter(),image,view_navigation::backdrop(self.viewer_checker,display_background));ui.painter().image(texture,image,Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),Color32::WHITE);ui.allocate_rect(viewport,egui::Sense::hover());}
                else{let (outer, viewport, image, scale) = self.alpha.item_navigation
                    .show_native_backdrop(ui, texture, size, self.alpha.tool, self.authoring.guides.rulers,view_navigation::backdrop(self.viewer_checker,display_background));
                self.paint_rulers(ui, outer, viewport, image.min, scale);
                super::transport::viewer_thirds(ui, viewport, image, self.pen.thirds, self.ux.prefs.guide_appearance.thirds_stroke());}
            }
        }
        super::transport::viewer_render_activity(ui.painter(),render_viewport,
            self.alpha.item_pending.is_some() && self.alpha.item_cancel.as_ref().is_some_and(|c|
                !c.load(std::sync::atomic::Ordering::Acquire)));
    }
}
impl Studio {
    pub(super) fn floating<'a>(&self, name: &'static str, size: [f32; 2]) -> egui::Window<'a> {
        let position = self
            .alpha
            .panel_positions
            .get(name)
            .copied()
            .unwrap_or(egui::pos2(35., 120.));
        let size = self
            .alpha
            .panel_sizes
            .get(name)
            .copied()
            .unwrap_or(Vec2::new(size[0], size[1]));
        egui::Window::new(name)
            .fixed_pos(position)
            .fixed_size(size)
            .scroll([false, true])
            .movable(false)
            .resizable(false)
    }
    pub(super) fn floating_events(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        response: &egui::Response,
    ) {
        let rect = response.rect;
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if rect.contains(pos) && ctx.layer_id_at(pos) == Some(response.layer_id) => {
                    let resize = pos.x > rect.right() - 18. && pos.y > rect.bottom() - 18.;
                    if resize || (pos.y < rect.top() + 28. && pos.x > rect.left() + 24.) {
                        self.alpha.panel_drag =
                            Some((name.into(), pos, rect.min, rect.size(), resize));
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some((id, start, base, size, resize)) = &self.alpha.panel_drag {
                        if id == name {
                            let delta = pos - *start;
                            if *resize {
                                self.alpha.panel_sizes.insert(
                                    name.into(),
                                    (*size + delta).max(egui::vec2(220., 160.)),
                                );
                            } else {
                                self.alpha
                                    .panel_positions
                                    .insert(name.into(), *base + delta);
                            }
                            ctx.request_repaint();
                        }
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } if self.alpha.panel_drag.as_ref().is_some_and(|d| d.0 == name) => {
                    let (_, start, base, size, resize) = self.alpha.panel_drag.take().unwrap();
                    if resize {
                        self.alpha.panel_sizes.insert(
                            name.into(),
                            (size + (pos - start)).max(egui::vec2(220., 160.)),
                        );
                    } else {
                        self.alpha
                            .panel_positions
                            .insert(name.into(), base + (pos - start));
                    }
                    ctx.request_repaint();
                }
                _ => (),
            }
        }
        ctx.layer_painter(response.layer_id).line_segment(
            [
                rect.right_bottom() - egui::vec2(13., 3.),
                rect.right_bottom() - egui::vec2(3., 13.),
            ],
            egui::Stroke::new(1., Color32::GRAY),
        );
    }
}

/// Shared composition and queued-snapshot shutter settings.
pub(super) fn motion_settings(
    ui: &mut egui::Ui,
    settings: &mut aetherflow_headless::document::MotionBlur,
) -> bool {
    let mut changed = ui.checkbox(&mut settings.enabled, "Motion Blur").changed();
    icons::property_row(ui, "Samples", |ui| {
        changed |= ui
            .add(icons::Number::new(&mut settings.samples).range(2..=32))
            .changed();
    });
    icons::property_row(ui, "Shutter Angle", |ui| {
        changed |= ui
            .add(
                icons::Number::new(&mut settings.shutter_angle)
                    .range(0.0..=720.)
                    .suffix("°"),
            )
            .changed();
    });
    changed
}

pub(super) fn scene_quality(ui: &mut egui::Ui, samples: &mut u32) -> bool {
    let old = *samples;
    icons::property_row(ui, "3D antialiasing", |ui| {
        egui::ComboBox::from_id_salt("3d-antialiasing")
            .width(ui.available_width())
            .truncate()
            .selected_text(match *samples {
                64 => "Ultra · 64 samples",
                16 => "Fine · 16 samples",
                4 => "Smooth · 4 samples",
                _ => "Off",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(samples, 1, "Off");
                ui.selectable_value(samples, 4, "Smooth · 4 samples");
                ui.selectable_value(samples, 16, "Fine · 16 samples");
                ui.selectable_value(samples, 64, "Ultra · 64 samples");
            })
            .response
            .on_hover_text(
                "Subpixel coverage and depth for 3D geometry. Applies to preview and render.",
            );
    });
    old != *samples
}

pub(super) fn scrub_strip(
    ui: &mut egui::Ui,
    frame: &mut i64,
    last: i64,
    fps: f64,
    timecode: bool,
) -> bool {
    scrub_strip_cached(ui, frame, last, fps, timecode, &[])
}

pub(super) fn scrub_strip_cached(
    ui: &mut egui::Ui,
    frame: &mut i64,
    last: i64,
    fps: f64,
    timecode: bool,
    cached: &[i64],
) -> bool {
    scrub_strip_with_range(ui, frame, last, fps, timecode, true, cached, None)
}

pub(super) fn scrub_strip_with_range(
    ui: &mut egui::Ui,
    frame: &mut i64,
    last: i64,
    fps: f64,
    timecode: bool,
    show_label: bool,
    cached: &[i64],
    marked: Option<&mut (i64, i64)>,
) -> bool {
    let previous = *frame;
    let mut trim_dragged = false;
    let last = last.max(0);
    *frame = (*frame).clamp(0, last);
    ui.horizontal(|ui| {
        let label = if timecode {
            let seconds = *frame as f64 / fps.max(1.);
            format!(
                "{:02}:{:02}:{:02}:{:02}",
                seconds as i64 / 3600,
                (seconds as i64 / 60) % 60,
                seconds as i64 % 60,
                (*frame as f64 % fps.max(1.)).floor() as i64
            )
        } else {
            format!("Frame {}", *frame)
        };
        if show_label {
            ui.add_sized([110., 26.], egui::Label::new(egui::RichText::new(label).monospace()));
        }
        let (r, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(24.), 26.),
            egui::Sense::click_and_drag(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Slider,
                true,
                "Viewer time · click or drag to scrub; green indicates cached frames",
            )
        });
        ui.painter()
            .rect_filled(r, 2., Color32::from_rgb(20, 23, 29));
        let frame_at = |pos: egui::Pos2| {
            (((pos.x - r.left()) / r.width()).clamp(0., 1.) * last as f32).round() as i64
        };
        let mut trimming = false;
        if let Some(marked) = marked {
            let x = |frame| r.left() + r.width() * frame as f32 / last.max(1) as f32;
            let left = x(marked.0);
            let right = if last == 0 { r.right() } else { x(marked.1) };
            let band_top = r.center().y;
            for (is_in, edge, label) in [
                (true, left, "Drag source In"),
                (false, right, "Drag source Out"),
            ] {
                let handle_center = if (right - left).abs() < 14. {
                    edge + if is_in { -6. } else { 6. }
                } else {
                    edge
                };
                let handle = Rect::from_center_size(
                    egui::pos2(
                        handle_center.clamp(r.left() + 5., r.right() - 5.),
                        (band_top + r.bottom()) * 0.5,
                    ),
                    egui::vec2(12., r.bottom() - band_top),
                );
                let grip = ui
                    .interact(handle, response.id.with(is_in), egui::Sense::drag())
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                grip.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, label));
                if grip.dragged() || grip.drag_stopped() {
                    trimming = true;
                    trim_dragged = true;
                    if let Some(pos) = ui.input(|input| input.pointer.latest_pos()) {
                        if is_in {
                            marked.0 = frame_at(pos).min(marked.1);
                        } else {
                            marked.1 = frame_at(pos).max(marked.0);
                        }
                    }
                }
            }
            let left = x(marked.0);
            let right = if last == 0 { r.right() } else { x(marked.1) };
            ui.painter().rect_filled(
                Rect::from_min_max(
                    egui::pos2(left, band_top),
                    egui::pos2((left + 1.).max(right).min(r.right()), r.bottom()),
                ),
                1.,
                Color32::from_rgb(50, 84, 105),
            );
            for (edge, direction) in [(left, 1.), (right, -1.)] {
                let color = Color32::from_rgb(130, 196, 228);
                ui.painter()
                    .vline(edge, band_top..=r.bottom(), egui::Stroke::new(2., color));
                ui.painter().hline(
                    edge.min(edge + direction * 5.)..=edge.max(edge + direction * 5.),
                    band_top,
                    egui::Stroke::new(2., color),
                );
            }
        }
        // Cells are centered on the same frame positions used by the scrubber.
        // Clip endpoint cells so first/last cached frames remain visible.
        for (first_cached, last_cached) in
            super::preview::cached_ranges(cached.iter().copied(), 0, last)
        {
            let (start, end) = if last == 0 {
                (0., 1.)
            } else {
                (
                    ((first_cached as f32 - 0.5) / last as f32).max(0.),
                    ((last_cached as f32 + 0.5) / last as f32).min(1.),
                )
            };
            ui.painter().with_clip_rect(r).rect_filled(
                Rect::from_min_max(
                    egui::pos2(r.left() + start * r.width(), r.top()),
                    egui::pos2(
                        (r.left() + end * r.width()).max(r.left() + start * r.width() + 1.),
                        r.top() + 3.,
                    ),
                ),
                0.,
                Color32::from_rgb(87, 190, 136),
            );
        }
        for i in 0..=10 {
            let x = r.left() + r.width() * i as f32 / 10.;
            ui.painter().vline(
                x,
                r.bottom() - if i % 5 == 0 { 10. } else { 5. }..=r.bottom(),
                egui::Stroke::new(1., Color32::from_gray(80)),
            );
        }
        let pressed_here = response.is_pointer_button_down_on()
            && ui.input(|input| input.pointer.primary_pressed());
        if !trimming
            && (pressed_here || response.clicked() || response.dragged() || response.drag_stopped())
        {
            if let Some(p) = ui.input(|input| input.pointer.latest_pos()) {
                *frame = frame_at(p);
                ui.ctx().request_repaint();
            }
        }
        let x = r.left() + r.width() * (*frame as f32 / last.max(1) as f32);
        let color = Color32::from_rgb(245, 180, 113);
        ui.painter()
            .vline(x, r.y_range(), egui::Stroke::new(1.5, color));
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(x - 5., r.top()),
                egui::pos2(x + 5., r.top()),
                egui::pos2(x, r.top() + 7.),
            ],
            color,
            egui::Stroke::NONE,
        ));
        // Keep help in the widget label: a floating tooltip here can reuse
        // the docked strip widget ID on egui's Tooltip layer and panic.
    });
    trim_dragged || previous != *frame
}

#[cfg(test)]
mod tests {
    use super::*;
    use aetherflow_headless::document::ProjectItem;

    #[test]
    fn matte_transport_waits_on_each_frame_and_stops_at_trim() {
        let mut frame = 10;
        for expected in 10..=12 {
            assert_eq!(frame, expected);
            assert_eq!(viewer_transport_next(frame, 12, false), None);
            match viewer_transport_next(frame, 12, true) {
                Some(next) => { assert_eq!(next, expected + 1); frame = next; }
                None => assert_eq!(frame, 12),
            }
        }
        assert_eq!(viewer_transport_next(13, 12, true), None);
    }

    #[test]
    fn docked_viewer_scrub_hover_keeps_transport_in_the_background_layer() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600., 250.));
        let mut frame = 14;
        let mut marks = (0, 24);
        for (time, pointer) in [
            (0., None),
            (0.1, Some(egui::pos2(300., 214.))),
            (1.5, Some(egui::pos2(300., 214.))),
            (3., Some(egui::pos2(300., 214.))),
            (3.1, Some(egui::pos2(131., 225.))),
            (4.5, Some(egui::pos2(131., 225.))),
            (6., Some(egui::pos2(131., 225.))),
        ] {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events: pointer.into_iter().map(egui::Event::PointerMoved).collect(),
                ..Default::default()
            }, |ui| {
                egui::Panel::bottom("hover-test").exact_size(50.).show(ui, |ui| {
                    scrub_strip_with_range(ui, &mut frame, 24, 24., false, true, &[14], Some(&mut marks));
                });
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            if time == 6. {
                assert_eq!(out.platform_output.cursor_icon, egui::CursorIcon::ResizeHorizontal);
            }
        }
        assert_eq!(frame, 14);
        assert_eq!(marks, (0, 24));
    }

    #[test]
    fn trimmed_layer_transport_uses_comp_frames_and_source_mark_clock() {
        let mut doc = editor::blank();
        let comp = doc.composition_mut();
        comp.fps = Time::new(24, 1).unwrap();
        let layer = comp.layers.first_mut().unwrap();
        layer.timing = Some(aetherflow_headless::document::LayerTiming {
            start: Time::new(3, 2).unwrap(),
            in_point: Time::new(5, 2).unwrap(),
            out_point: Time::new(7, 2).unwrap(),
        });
        let comp = doc.composition();
        let layer = &comp.layers[0];
        let range = ViewerTransportRange::for_layer(comp, layer).unwrap();
        let source_rate = Time::new(30, 1).unwrap();
        assert_eq!((range.first, range.last), (60, 83));
        assert_eq!(range.source_mark(60, comp.fps, source_rate), 30);
        assert_eq!(range.source_mark(61, comp.fps, source_rate), 31);
        assert_eq!(range.viewer_mark(31, comp.fps, source_rate), 61);
        assert_eq!(range.viewer_mark(5, comp.fps, source_rate), 60);
        assert_eq!(range.viewer_mark(120, comp.fps, source_rate), 83);
        assert_eq!(
            aetherflow_headless::tracking::source_time(&doc, &layer.id, 61).unwrap(),
            Time::new(25, 24).unwrap(),
        );
        assert!(aetherflow_headless::tracking::source_time(&doc, &layer.id, 59).is_err());
        assert!(aetherflow_headless::tracking::source_time(&doc, &layer.id, 84).is_err());
    }

    #[test]
    fn item_space_uses_source_transport_without_starting_composition_playback() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.alpha.item_view = true;
        let context = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(500., 400.));
        let event = |pressed, repeat| egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed,
            repeat,
            modifiers: egui::Modifiers::NONE,
        };
        let mut draw = |events| {
            let mut out = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    studio.alpha.item_playback_view = Some((rect, ui.layer_id()));
                    studio.app_shortcuts(ui.ctx());
                    studio.timeline_playback_shortcut(ui.ctx());
                    studio.item_transport(ui, "fixture", 10, ITEM_DEFAULT_FPS, false, true);
                },
            );
            out.textures_delta.clear();
            assert!(!studio.playing);
            assert!(studio.ux.previous_tool.is_none());
            studio.alpha.item_play_next.is_some()
        };
        let pointer = egui::Event::PointerMoved(egui::pos2(40., 40.));
        draw(vec![pointer]);
        assert!(draw(vec![event(true, false)]));
        assert!(draw(vec![event(true, true)]));
        draw(vec![event(false, false)]);
        assert!(!draw(vec![event(true, false)]));
    }

    #[test]
    fn item_marks_preserve_fractional_rate_and_inclusive_last_frame() {
        let fps = Time::new(30_000, 1001).unwrap();
        let duration = Time::new(1, 1).unwrap();
        let last = item_last_frame(fps, duration);
        assert_eq!(last, 29);
        let mut marks = ItemMarks::default();
        marks.mark_in(6);
        marks.mark_out(10);
        assert_eq!(marks.range(last), (6, 10));
        assert_eq!(item_sample(6, fps).unwrap(), Time::new(1001, 5000).unwrap());
        marks.mark_out(3);
        assert_eq!(marks.range(last), (3, 3));
        marks.mark_in(50);
        assert_eq!(marks.range(last), (29, 29));
    }

    #[test]
    fn item_viewer_marked_clip_inserts_at_playhead_and_undoes() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = editor::demo();
        doc.assets.push(ProjectItem {
            id: "source-item-test".into(),
            name: "Source item".into(),
            kind: "video".into(),
            size: [1920., 1080.],
            color_linear: [1.; 4],
            path: Some("/fixture/source.mov".into()),
            duration: Some(1.),
            path_geometry: None,
            primitive: None,
            shape: None,
        });
        editor::feature(&mut doc, "project-items.v1");
        editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();
        studio.replace_project(doc);
        let before = studio.session.snapshot().document;
        let id = "source-item-test";
        studio.alpha.item_marks_session = Some(studio.session.session_id());
        studio.alpha.item_marks.insert(
            id.into(),
            ItemMarks {
                first: Some(6),
                last: Some(10),
                fps: Some(Time::new(30_000, 1001).unwrap()),
            },
        );
        studio.insert_source_clip(id, 4, None);
        let after = studio.session.snapshot().document;
        let added = after
            .composition()
            .layers
            .iter()
            .find(|layer| layer.source.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("{}", studio.status));
        let timing = added.timing.as_ref().unwrap();
        let in_point = evaluate::frame_time(after.composition(), 4).unwrap();
        let rate = Time::new(30_000, 1001).unwrap();
        let source_in = item_sample(6, rate).unwrap();
        let source_out = item_sample(11, rate).unwrap();
        assert_eq!(timing.in_point, in_point);
        assert_eq!(evaluate::source_time(added, in_point).unwrap(), source_in);
        assert_eq!(
            evaluate::source_time(added, timing.out_point).unwrap(),
            source_out
        );
        studio.history(false);
        assert_eq!(studio.session.snapshot().document, before);
    }

    #[test]
    fn device_loss_keeps_render_queue_pending_without_starting_it() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.gpu_device_lost = Some("synthetic loss".into());
        studio.alpha.queue_running = true;
        let pending = studio.alpha.queue.len();

        studio.run_queue(&egui::Context::default());

        assert!(!studio.alpha.queue_running);
        assert_eq!(studio.alpha.queue.len(), pending);
        assert!(studio.export_job.is_none());
    }

    fn item_test_psd_2x2() -> Vec<u8> {
        let pixels = [
            [240u8, 40, 12, 128],
            [10, 50, 90, 255],
            [20, 60, 100, 64],
            [30, 70, 110, 0],
        ];
        let mut bytes = b"8BPS".to_vec();
        bytes.extend(1u16.to_be_bytes());
        bytes.extend([0; 6]);
        bytes.extend(4u16.to_be_bytes());
        bytes.extend(2u32.to_be_bytes());
        bytes.extend(2u32.to_be_bytes());
        bytes.extend(8u16.to_be_bytes());
        bytes.extend(3u16.to_be_bytes());
        bytes.extend(0u32.to_be_bytes());
        bytes.extend(0u32.to_be_bytes());
        bytes.extend(0u32.to_be_bytes());
        bytes.extend(0u16.to_be_bytes());
        for channel in 0..4 {
            for pixel in pixels {
                bytes.push(pixel[channel]);
            }
        }
        bytes
    }

    fn item_test_filled_pdf() -> Vec<u8> {
        let stream = "1 0 0 rg 0 0 64 36 re f\n";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 64 36] /Resources << >> /Contents 4 0 R >>".to_owned(),
            format!("<< /Length {} >>\nstream\n{}endstream", stream.len(), stream),
        ];
        let mut pdf = "%PDF-1.4\n".to_owned();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf += &format!("{} 0 obj\n{}\nendobj\n", index + 1, object);
        }
        let xref = pdf.len();
        pdf += "xref\n0 5\n0000000000 65535 f \n";
        for offset in offsets {
            pdf += &format!("{offset:010} 00000 n \n");
        }
        pdf += &format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
        pdf.into_bytes()
    }

    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        s
    }

    fn mask_fixture(name: &str) -> aetherflow_headless::document::Mask {
        aetherflow_headless::document::Mask {
            id: Some(format!("fixture-{}", name.to_lowercase())),
            name: Some(name.into()),
            shape: aetherflow_headless::document::Shape {
                kind: "rectangle".into(),
                points: vec![[0., 0.], [24., 18.]],
            },
            inverted: false,
            enabled: true,
            mode: "add".into(),
            opacity: 1.,
            feather: 0.,
            feather_y: None,
            expansion: 0.,
        }
    }

    #[test]
    fn native_mask_feather_axes_unlink_key_and_undo_roundtrip() {
        let mut s=studio();
        let mut document=editor::blank();
        for f in ["shape-masks.v1","mask-identities.v1"] { editor::feature(&mut document,f); }
        let id=document.composition().layers[0].id.clone();
        let mut mask=mask_fixture("Feather");
        mask.feather=5.;
        let mask_id=mask.id.clone().unwrap();
        document.composition_mut().layers[0].masks=vec![mask];
        s.replace_project(document);
        s.select_layer(&id);
        let before=s.session.snapshot().document;
        let ctx=egui::Context::default();
        let frame=|s:&mut Studio,events| {
            let mut output=ctx.run_ui(egui::RawInput {
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(520.,700.))),
                events,..Default::default()
            },|root| {
                egui::CentralPanel::default().show(root,|ui| {
                    let mut state=egui::collapsing_header::CollapsingState::load_with_default_open(
                        ui.ctx(),ui.make_persistent_id(("mask-module",&id,&mask_id)),true);
                    state.set_open(true);state.store(ui.ctx());
                    s.mask_controls(ui);
                });
            });
            output.textures_delta.clear();
            output
        };
        let _=frame(&mut s,vec![]);
        let output=frame(&mut s,vec![]);
        let pos=output.shapes.iter().find_map(|shape|match &shape.shape {
            egui::Shape::Text(t) if t.galley.text()=="Separate Feather X/Y"=>Some(t.pos+t.galley.size()*0.5),
            _=>None
        }).expect("feather axis control visible");
        for pressed in [true,false] {
            let _=frame(&mut s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {
                pos,pressed,button:egui::PointerButton::Primary,modifiers:egui::Modifiers::NONE
            }]);
        }
        let unlinked=s.session.snapshot().document;
        assert_eq!(unlinked.composition().layers[0].masks[0].feather_y,Some(5.));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,before);
        s.session.redo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,unlinked);
        s.edit_mask_property(&id,0,"featherY",serde_json::json!(12.));
        let axes=s.session.snapshot().document;
        assert_eq!(axes.composition().layers[0].masks[0].feather_axes(),[5.,12.]);
        s.toggle_mask_property_key(&id,0,"featherY");
        let keyed=s.session.snapshot().document;
        assert_eq!(Document::parse(&keyed.serialize().unwrap()).unwrap(),keyed);
        assert!(keyed.composition().layers[0].tracks.iter().any(|t|t.property.ends_with("/featherY")));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,axes);
    }

    #[test]
    fn legacy_mask_reorder_preserves_contour_names_and_undo_restores_missing_identity() {
        let mut studio = studio();
        let mut document = editor::blank();
        editor::feature(&mut document, "shape-masks.v1");
        let layer_id = document.composition().layers[0].id.clone();
        let mut first = mask_fixture("First fixture");
        first.id = None;
        first.name = None;
        first.shape.points = vec![[1., 2.], [31., 42.]];
        let mut second = mask_fixture("Second fixture");
        second.id = None;
        second.name = None;
        second.shape.points = vec![[101., 102.], [131., 142.]];
        document.composition_mut().layers[0].masks = vec![first.clone(), second.clone()];
        studio.replace_project(document);
        let before = studio.session.snapshot();
        let masks = &before.document.composition().layers[0].masks;
        assert_eq!(
            aetherflow_headless::mask_animation::display_name(&masks[0], 0),
            "Mask 1"
        );
        assert_eq!(
            aetherflow_headless::mask_animation::display_name(&masks[1], 1),
            "Mask 2"
        );

        studio.reorder_mask_stack(&layer_id, masks.clone(), 0, 1, before.revision);

        let reordered = studio.session.snapshot();
        let masks = &reordered.document.composition().layers[0].masks;
        assert_eq!(masks[0].shape, second.shape);
        assert_eq!(masks[1].shape, first.shape);
        assert_eq!(
            aetherflow_headless::mask_animation::display_name(&masks[0], 0),
            "Mask 2"
        );
        assert_eq!(
            aetherflow_headless::mask_animation::display_name(&masks[1], 1),
            "Mask 1"
        );
        let first_id = masks[0].id.as_deref().unwrap();
        let second_id = masks[1].id.as_deref().unwrap();
        assert_ne!(first_id, second_id);
        assert!(reordered
            .document
            .required_features
            .iter()
            .any(|feature| feature == aetherflow_headless::mask_animation::FEATURE_IDENTITIES));

        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before.document);
        assert_eq!(
            studio.session.snapshot().document.composition().layers[0].masks,
            vec![first, second]
        );
    }

    #[test]
    fn first_legacy_mask_key_upgrades_identity_and_undoes_as_one_action() {
        let mut s = studio();
        let mut document = editor::blank();
        editor::feature(&mut document, "shape-masks.v1");
        let layer_id = document.composition().layers[0].id.clone();
        let mut legacy_mask = mask_fixture("Legacy");
        legacy_mask.id = None;
        legacy_mask.name = None;
        document.composition_mut().layers[0].masks = vec![legacy_mask];
        s.replace_project(document);
        let before = s.session.snapshot().document;

        s.toggle_mask_property_key(&layer_id, 0, "opacity");

        let keyed = s.session.snapshot().document;
        let layer = keyed
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let id = layer.masks[0].id.as_deref().unwrap();
        assert!(keyed
            .required_features
            .iter()
            .any(|feature| feature == aetherflow_headless::mask_animation::FEATURE_IDENTITIES));
        assert!(keyed
            .required_features
            .iter()
            .any(|feature| feature == aetherflow_headless::mask_animation::FEATURE_ANIMATED));
        assert_eq!(
            layer
                .tracks
                .iter()
                .find(|track| track.property
                    == aetherflow_headless::mask_animation::property(id, "opacity"))
                .unwrap()
                .keys
                .len(),
            1
        );

        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }

    #[test]
    fn stale_mask_rename_after_reorder_does_not_retarget_by_index() {
        let mut s = studio();
        let mut document = editor::blank();
        editor::feature(&mut document, "shape-masks.v1");
        let layer_id = document.composition().layers[0].id.clone();
        document.composition_mut().layers[0].masks =
            vec![mask_fixture("First"), mask_fixture("Second")];
        editor::feature(
            &mut document,
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
        );
        s.replace_project(document);
        let initial = s.session.snapshot();
        let expected_mask = initial.document.composition().layers[0].masks[0].clone();
        let draft = ux::MaskRenameDraft {
            layer_id: layer_id.clone(),
            index: 0,
            name: "Wrong target".into(),
            focus: false,
            session_id: initial.session_id,
            revision: initial.revision,
            mask_id: expected_mask.id.clone(),
            expected_mask,
        };
        let mut reordered = initial.document;
        reordered.composition_mut().layers[0].masks.swap(0, 1);
        s.replace_project(reordered);
        let revision = s.session.revision();

        s.rename_mask(draft);

        let result = s.session.snapshot().document;
        assert_eq!(s.session.revision(), revision);
        assert_eq!(
            result.composition().layers[0].masks[0].name.as_deref(),
            Some("Second")
        );
        assert_eq!(
            result.composition().layers[0].masks[1].name.as_deref(),
            Some("First")
        );
    }

    #[test]
    fn dirty_point_draft_blocks_mask_rename_without_mutation() {
        let mut s = studio();
        let mut document = editor::blank();
        editor::feature(&mut document, "shape-masks.v1");
        let layer_id = document.composition().layers[0].id.clone();
        document.composition_mut().layers[0].masks = vec![mask_fixture("Before")];
        editor::feature(
            &mut document,
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
        );
        s.replace_project(document);
        let layer = s.layer().unwrap();
        s.edit_pen_path(&layer, Some(0));
        s.pen.points[0][0] += 3.0;
        let snapshot = s.session.snapshot();
        let mask = snapshot.document.composition().layers[0].masks[0].clone();
        let draft = ux::MaskRenameDraft {
            layer_id,
            index: 0,
            name: "After".into(),
            focus: false,
            session_id: snapshot.session_id,
            revision: snapshot.revision,
            mask_id: mask.id.clone(),
            expected_mask: mask,
        };
        let revision = snapshot.revision;

        s.rename_mask(draft);

        assert_eq!(s.session.revision(), revision);
        assert_eq!(
            s.session.snapshot().document.composition().layers[0].masks[0]
                .name
                .as_deref(),
            Some("Before")
        );
        assert!(s.status.contains("unsaved edits"));
    }
    #[test]
    fn pre_cancelled_item_preview_stops_before_source_access() {
        let error = item_gpu_preview(editor::blank(), None, None, 0, "", &|| true)
            .err()
            .unwrap();
        assert!(error.to_lowercase().contains("cancel"), "{error}");
    }

    #[test]
    fn item_preview_identity_tracks_external_source_replacement() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-item-identity-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("source.bin");
        std::fs::write(&path, [1u8, 2, 3]).unwrap();
        let asset = ProjectItem {
            id: "identity-source".into(),
            name: "Identity source".into(),
            kind: "image".into(),
            path: Some(path.to_string_lossy().into_owned()),
            size: [1., 1.],
            color_linear: [1.; 4],
            duration: None,
            shape: None,
            path_geometry: None,
            primitive: None,
        };
        let document = editor::blank();
        let before = item_source_identity(&document, Some(&asset), None, 0);
        std::fs::write(&path, [1u8, 2, 3, 4]).unwrap();
        let after = item_source_identity(&document, Some(&asset), None, 0);
        assert_ne!(before, after);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires the native Movie helper and host Metal GPU; validates the Item Viewer video route"]
    fn native_item_video_preview_accepts_the_decoder_frame_identity() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
        let (decoded, decoded_key) =
            aetherflow_headless::media::decode_gpu_video_source_with_key(&path, time).unwrap();
        let canonical_key =
            aetherflow_headless::media::gpu_video_source_cache_key(&path, time).unwrap();
        assert_eq!(decoded_key, canonical_key);
        assert_eq!(decoded.display_size, [960, 540]);

        let asset = ProjectItem {
            id: "item-viewer-video-source".into(),
            name: "GPU video preview source".into(),
            kind: "video".into(),
            path: Some(path.to_string_lossy().into_owned()),
            size: [640., 360.],
            color_linear: [1.; 4],
            duration: Some(1.),
            shape: None,
            path_geometry: None,
            primitive: None,
        };
        let doc = editor::blank();
        let source_identity = item_source_identity(&doc, Some(&asset), None, 0);
        assert_eq!(
            source_identity,
            format!("asset|{}|{canonical_key}", asset.id),
            "the preview identity retains source fingerprint, decoder profile, and exact PTS"
        );
        let display = item_gpu_preview(
            doc.clone(),
            Some(asset.clone()),
            None,
            0,
            &source_identity,
            &|| false,
        )
        .unwrap();
        assert_eq!([display.width(), display.height()], [960, 540]);

        let next_time = aetherflow_headless::document::Time::new(1, 24).unwrap();
        let (_, next_decoded_key) =
            aetherflow_headless::media::decode_gpu_video_source_with_key(&path, next_time).unwrap();
        let next_canonical_key =
            aetherflow_headless::media::gpu_video_source_cache_key(&path, next_time).unwrap();
        assert_eq!(next_decoded_key, next_canonical_key);
        let next_identity = item_source_identity(&doc, Some(&asset), None, 1);
        assert_ne!(
            source_identity, next_identity,
            "a one-frame PTS change updates identity"
        );
        assert_eq!(
            next_identity,
            format!("asset|{}|{next_canonical_key}", asset.id)
        );
        let next_display =
            item_gpu_preview(doc, Some(asset), None, 1, &next_identity, &|| false).unwrap();
        assert_eq!([next_display.width(), next_display.height()], [960, 540]);
    }

    #[test]
    #[ignore = "requires host Metal GPU; exercises scaled native shape Item Viewer previews"]
    fn native_item_preview_large_matte_accepts_its_thumbnail_transform() {
        let asset = aetherflow_headless::document::ProjectItem {
            id: "large-iris".into(),
            name: "Large iris".into(),
            kind: "solid".into(),
            path: None,
            size: [1800., 650.],
            color_linear: [1.; 4],
            duration: None,
            shape: Some(aetherflow_headless::document::Shape {
                kind: "ellipse".into(),
                points: vec![[0., 0.], [1800., 650.]],
            }),
            path_geometry: None,
            primitive: None,
        };
        let doc = editor::blank();
        let source_identity = item_source_identity(&doc, Some(&asset), None, 0);
        let preview = item_gpu_preview(doc, Some(asset), None, 0, &source_identity, &|| false)
            .expect("Item Viewer adds the feature required by its thumbnail transform");
        assert_eq!([preview.width(), preview.height()], [640, 232]);
    }

    #[test]
    #[ignore="requires host Metal GPU; explicit source color native Item Viewer proof"]
    fn native_item_video_explicit_color_override_updates_viewer_pixels_and_identity(){
        use aetherflow_headless::video_input_color::{self,Mode,SdrProfile};
        let path_source=std::env::var_os("AFS_REVIEW_SDR_VIDEO").expect("Provide the authorized local qualification fixture explicitly");
        let path=std::path::Path::new(&path_source);
        let asset=ProjectItem{id:"raw-sdr-video-preview".into(),name:"Tagged source".into(),kind:"video".into(),path:Some(path.to_string_lossy().into_owned()),size:[16.,16.],color_linear:[1.;4],duration:Some(1.),shape:None,path_geometry:None,primitive:None};
        let mut doc=editor::blank();doc.assets.push(asset.clone());editor::feature(&mut doc,"project-items.v1");editor::feature(&mut doc,"media-sources.v1");
        video_input_color::set(&mut doc,&asset.id,Mode::Embedded).unwrap();
        let key=item_source_identity(&doc,Some(&asset),None,0);let tagged=item_gpu_preview(doc.clone(),Some(asset.clone()),None,0,&key,&||false).unwrap();
        video_input_color::set(&mut doc,&asset.id,Mode::Explicit(SdrProfile::Srgb)).unwrap();let changed=item_source_identity(&doc,Some(&asset),None,0);assert_ne!(key,changed);
        let overridden=item_gpu_preview(doc,Some(asset),None,0,&changed,&||false).unwrap();
        let sample=|display:&aetherflow_headless::gpu_display::GpuDisplayTexture|{
            let context=aetherflow_headless::gpu_context::shared().unwrap();let stride=(display.width()*4).div_ceil(eframe::wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)*eframe::wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let buffer=context.device.create_buffer(&eframe::wgpu::BufferDescriptor{label:Some("Explicit video source preview proof"),size:u64::from(stride)*u64::from(display.height()),usage:eframe::wgpu::BufferUsages::COPY_DST|eframe::wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
            let mut enc=context.device.create_command_encoder(&Default::default());enc.copy_texture_to_buffer(eframe::wgpu::TexelCopyTextureInfo{texture:display.texture(),mip_level:0,origin:eframe::wgpu::Origin3d::ZERO,aspect:eframe::wgpu::TextureAspect::All},eframe::wgpu::TexelCopyBufferInfo{buffer:&buffer,layout:eframe::wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(stride),rows_per_image:Some(display.height())}},eframe::wgpu::Extent3d{width:display.width(),height:display.height(),depth_or_array_layers:1});
            let submission=context.queue.submit([enc.finish()]);let(tx,rx)=mpsc::channel();buffer.slice(..).map_async(eframe::wgpu::MapMode::Read,move|result|{let _=tx.send(result);});context.device.poll(eframe::wgpu::PollType::Wait{submission_index:Some(submission),timeout:Some(Duration::from_secs(10))}).unwrap();rx.recv().unwrap().unwrap();let m=buffer.slice(..).get_mapped_range().unwrap();<[u8;4]>::try_from(&m[..4]).unwrap()
        };
        let a=sample(&tagged);let b=sample(&overridden);assert!(a[0]>b[0]+5,"actual viewer source override pixels {a:?} {b:?}");assert_eq!(a[3],255);assert_eq!(b[3],255);eprintln!("actual Item Viewer encoded display tagged Rec709 {a:?} vs override sRGB {b:?}");
    }
    #[test]
    #[ignore = "requires host Metal GPU; validates the native Item Viewer image route"]
    fn native_item_image_preview_keeps_alpha_on_gpu() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-item-viewer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("source.png");
        let source =
            image::RgbaImage::from_raw(2, 1, vec![200, 100, 20, 128, 25, 180, 240, 64]).unwrap();
        source.save(&path).unwrap();
        let asset = ProjectItem {
            id: "item-viewer-source".into(),
            name: "GPU preview source".into(),
            kind: "image".into(),
            path: Some(path.to_string_lossy().into_owned()),
            size: [2., 1.],
            color_linear: [1.; 4],
            duration: None,
            shape: None,
            path_geometry: None,
            primitive: None,
        };
        let doc = editor::blank();
        let source_identity = item_source_identity(&doc, Some(&asset), None, 0);
        let display = item_gpu_preview(
            doc.clone(),
            Some(asset.clone()),
            None,
            0,
            &source_identity,
            &|| false,
        )
        .unwrap();
        assert_eq!((display.width(), display.height()), (2, 1));

        let context = aetherflow_headless::gpu_context::shared().unwrap();
        let row_bytes = display.width() * 4;
        let stride = row_bytes.div_ceil(eframe::wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * eframe::wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = context
            .device
            .create_buffer(&eframe::wgpu::BufferDescriptor {
                label: Some("Item Viewer native display parity readback"),
                size: u64::from(stride) * u64::from(display.height()),
                usage: eframe::wgpu::BufferUsages::COPY_DST | eframe::wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
        let mut encoder = context.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            eframe::wgpu::TexelCopyTextureInfo {
                texture: display.texture(),
                mip_level: 0,
                origin: eframe::wgpu::Origin3d::ZERO,
                aspect: eframe::wgpu::TextureAspect::All,
            },
            eframe::wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: eframe::wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(display.height()),
                },
            },
            eframe::wgpu::Extent3d {
                width: display.width(),
                height: display.height(),
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(eframe::wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(eframe::wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        let mut actual = Vec::new();
        for y in 0..display.height() as usize {
            for x in 0..display.width() as usize {
                let offset = y * stride as usize + x * 4;
                actual.push(<[u8; 4]>::try_from(&mapped[offset..offset + 4]).unwrap());
            }
        }
        for (pixel, expected) in actual.iter().zip([[100, 50, 10, 128], [6, 45, 60, 64]]) {
            for channel in 0..4 {
                assert!(
                    pixel[channel].abs_diff(expected[channel]) <= 1,
                    "channel {channel}: {} != {}",
                    pixel[channel],
                    expected[channel]
                );
            }
        }
        drop(mapped);
        buffer.unmap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires host Metal GPU; validates the native Item Viewer imported-vector route"]
    fn native_item_vector_preview_renders_bounded_svg_on_gpu() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-item-vector-viewer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("source.svg");
        std::fs::write(
            &path,
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2" viewBox="0 0 4 2"><rect width="2" height="2" fill="#ff0000"/><rect x="2" width="2" height="2" fill="#00ff00"/></svg>"##,
        )
        .unwrap();
        let asset = ProjectItem {
            id: "item-viewer-vector".into(),
            name: "GPU vector preview".into(),
            kind: "vector".into(),
            path: Some(path.to_string_lossy().into_owned()),
            size: [4., 2.],
            color_linear: [1.; 4],
            duration: None,
            shape: None,
            path_geometry: None,
            primitive: None,
        };
        let doc = editor::blank();
        let source_identity = item_source_identity(&doc, Some(&asset), None, 0);
        render::reset_cpu_pixel_path_counters();
        render::reset_gpu_vector_frame_cache_stats();
        let display = item_gpu_preview(
            doc.clone(),
            Some(asset.clone()),
            None,
            0,
            &source_identity,
            &|| false,
        )
        .unwrap();
        assert_eq!((display.width(), display.height()), (4, 2));
        assert_eq!(
            render::gpu_vector_frame_cache_stats(),
            render::GpuVectorFrameCacheStats { hits: 0, misses: 1 }
        );
        let _cached_display = item_gpu_preview(
            doc.clone(),
            Some(asset.clone()),
            None,
            0,
            &source_identity,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            render::gpu_vector_frame_cache_stats(),
            render::GpuVectorFrameCacheStats { hits: 1, misses: 1 },
            "identical bytes/profile/time/depth/HDR/device reuse the resident frame"
        );

        let context = aetherflow_headless::gpu_context::shared().unwrap();
        let stride = 256u32;
        let buffer = context
            .device
            .create_buffer(&eframe::wgpu::BufferDescriptor {
                label: Some("Item Viewer imported SVG pixel readback"),
                size: u64::from(stride) * u64::from(display.height()),
                usage: eframe::wgpu::BufferUsages::COPY_DST | eframe::wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
        let mut encoder = context.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            eframe::wgpu::TexelCopyTextureInfo {
                texture: display.texture(),
                mip_level: 0,
                origin: eframe::wgpu::Origin3d::ZERO,
                aspect: eframe::wgpu::TextureAspect::All,
            },
            eframe::wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: eframe::wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(display.height()),
                },
            },
            eframe::wgpu::Extent3d {
                width: display.width(),
                height: display.height(),
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(eframe::wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(eframe::wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        assert_eq!(&mapped[0..4], &[255, 0, 0, 255]);
        assert_eq!(&mapped[3 * 4..4 * 4], &[0, 255, 0, 255]);
        drop(mapped);
        buffer.unmap();

        let mut oversized_svg = String::from(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2" viewBox="0 0 4 2"><rect width="2" height="2" fill="#ff0000"/><rect x="2" width="2" height="2" fill="#00ff00"/><!--"##,
        );
        oversized_svg.extend(std::iter::repeat_n('x', 3 * 1024 * 1024));
        oversized_svg.push_str("--></svg>");
        std::fs::write(&path, oversized_svg.as_bytes()).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > 2 * 1024 * 1024);
        let replacement_identity = item_source_identity(&doc, Some(&asset), None, 0);
        let large_display = item_gpu_preview(
            doc.clone(),
            Some(asset.clone()),
            None,
            0,
            &replacement_identity,
            &|| false,
        )
        .unwrap();
        assert_eq!((large_display.width(), large_display.height()), (4, 2));
        assert_eq!(
            render::gpu_vector_frame_cache_stats(),
            render::GpuVectorFrameCacheStats { hits: 1, misses: 2 },
            "same path with replaced contents must miss the source-identity cache"
        );
        aetherflow_headless::media::purge_caches();
        let purged_identity = item_source_identity(&doc, Some(&asset), None, 0);
        let _after_purge = item_gpu_preview(
            doc.clone(),
            Some(asset.clone()),
            None,
            0,
            &purged_identity,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            render::gpu_vector_frame_cache_stats(),
            render::GpuVectorFrameCacheStats { hits: 1, misses: 3 },
            "project cache purge drops the imported vector frame"
        );
        aetherflow_headless::media::purge_caches();
        render::reset_gpu_vector_frame_cache_stats();
        let source_path = std::path::Path::new(asset.path.as_deref().unwrap());
        let t0 = aetherflow_headless::document::Time::new(0, 1).unwrap();
        let t1 = aetherflow_headless::document::Time::new(1, 24).unwrap();
        let (static_pixels_t0, source_key_t0) =
            render::render_vector_source_gpu_cancelable(source_path, t0, 32, true, &|| false)
                .unwrap();
        let (static_pixels_t1, source_key_t1) =
            render::render_vector_source_gpu_cancelable(source_path, t1, 32, true, &|| false)
                .unwrap();
        assert_eq!(source_key_t0, source_key_t1);
        assert_eq!(static_pixels_t0.time(), t0);
        assert_eq!(static_pixels_t1.time(), t1);
        assert_eq!(
            render::gpu_vector_frame_cache_stats(),
            render::GpuVectorFrameCacheStats { hits: 1, misses: 1 },
            "static SVG pixels are reused across timeline times and retimed as metadata"
        );
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default(),
            "Item Viewer SVG should stay on the resident vector render route"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires host Metal GPU and afs-movie; validates Item Viewer PSD/PDF native-source routes"]
    fn native_item_psd_pdf_previews_keep_source_identity_and_gpu_pixels() {
        let _context = aetherflow_headless::gpu_context::shared().expect("host GPU");
        let root = std::env::temp_dir().join(format!(
            "aetherflow-item-artwork-viewer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let doc = editor::blank();
        let serialized = doc.serialize().unwrap();

        let pdf_path = root.join("source.pdf");
        std::fs::write(&pdf_path, item_test_filled_pdf()).unwrap();
        let pdf =
            aetherflow_headless::media::import(&pdf_path, &root, "item-viewer-pdf-source".into())
                .unwrap();
        assert_eq!(pdf.kind, "image");
        assert!(
            std::path::Path::new(pdf.path.as_deref().unwrap())
                .extension()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf")),
            "Item Viewer keeps the original PDF source path"
        );
        aetherflow_headless::media::purge_caches();
        aetherflow_headless::media::reset_gpu_media_source_counters();
        render::reset_gpu_vector_frame_cache_stats();
        render::reset_cpu_pixel_path_counters();
        aetherflow_headless::gpu_frame::reset_cpu_image_upload_calls();
        let pdf_t0_identity = item_source_identity(&doc, Some(&pdf), None, 0);
        let pdf_t0 = item_gpu_preview(
            doc.clone(),
            Some(pdf.clone()),
            None,
            0,
            &pdf_t0_identity,
            &|| false,
        )
        .unwrap();
        assert_eq!((pdf_t0.width(), pdf_t0.height()), (64, 36));
        let pdf_t1_identity = item_source_identity(&doc, Some(&pdf), None, 1);
        let pdf_t1 = item_gpu_preview(
            doc.clone(),
            Some(pdf.clone()),
            None,
            1,
            &pdf_t1_identity,
            &|| false,
        )
        .unwrap();
        assert_eq!((pdf_t1.width(), pdf_t1.height()), (64, 36));
        assert_eq!(
            render::gpu_vector_frame_cache_stats(),
            render::GpuVectorFrameCacheStats { hits: 1, misses: 1 },
            "static PDF pixels should share the source cache across viewer frames"
        );
        assert_eq!(
            aetherflow_headless::media::gpu_media_source_counters().native_artwork_renders,
            1
        );
        aetherflow_headless::media::purge_caches();
        let pdf_after_purge = item_source_identity(&doc, Some(&pdf), None, 0);
        let _ = item_gpu_preview(
            doc.clone(),
            Some(pdf.clone()),
            None,
            0,
            &pdf_after_purge,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            render::gpu_vector_frame_cache_stats(),
            render::GpuVectorFrameCacheStats { hits: 1, misses: 2 },
            "project cache purge drops the resident PDF preview"
        );
        assert_eq!(
            aetherflow_headless::media::gpu_media_source_counters().native_artwork_renders,
            2
        );

        let psd_path = root.join("source.psd");
        std::fs::write(&psd_path, item_test_psd_2x2()).unwrap();
        let psd =
            aetherflow_headless::media::import(&psd_path, &root, "item-viewer-psd-source".into())
                .unwrap();
        aetherflow_headless::media::purge_caches();
        aetherflow_headless::media::reset_gpu_media_source_counters();
        render::reset_cpu_pixel_path_counters();
        aetherflow_headless::gpu_frame::reset_cpu_image_upload_calls();
        for frame in [0, 1] {
            let identity = item_source_identity(&doc, Some(&psd), None, frame);
            let display = item_gpu_preview(
                doc.clone(),
                Some(psd.clone()),
                None,
                frame,
                &identity,
                &|| false,
            )
            .unwrap();
            assert_eq!((display.width(), display.height()), (2, 2));
        }
        let psd_counters = aetherflow_headless::media::gpu_media_source_counters();
        assert_eq!(psd_counters.image_decode_cache_misses, 1);
        assert_eq!(psd_counters.image_decode_cache_hits, 1);
        assert_eq!(psd_counters.decoded_image_bytes, 16);
        assert_eq!(
            render::cpu_pixel_path_counters(),
            render::CpuPixelPathCounters::default()
        );
        assert_eq!(aetherflow_headless::gpu_frame::cpu_image_upload_calls(), 0);
        assert_eq!(doc.serialize().unwrap(), serialized);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn direct_queue_defaults_and_reuses_saved_output_settings() {
        let mut s = studio();
        s.ux.prefs.render_defaults = None;
        s.dispatch("export", &egui::Context::default());
        assert!(!s.export_dialog);
        let job = s.alpha.queue.back().unwrap();
        assert!(job.movie && !job.keep_sequence);
        assert_eq!(job.codec, movie::Codec::Prores4444);
        assert_eq!(job.path.parent().unwrap().file_name().unwrap(), "Desktop");
        s.ux.prefs.render_defaults = Some(RenderDefaults {
            image_format: export::ImageFormat::Exr32,
            color_profile:Default::default(),
            folder: std::env::temp_dir(),
            movie: true,
            codec: movie::Codec::H264,
            keep_sequence: false,
        });
        s.dispatch("export", &egui::Context::default());
        let job = s.alpha.queue.back().unwrap();
        assert_eq!(job.codec, movie::Codec::H264);
        assert_eq!(
            export::image_format(&job.document),
            export::ImageFormat::Exr32
        );
        assert_eq!(job.path.parent().unwrap(), std::env::temp_dir());
    }
    #[test]
    fn named_output_preset_roundtrips_without_changing_queue_destinations() {
        let mut studio = studio();
        studio.enqueue_composition();
        let job = studio.alpha.queue.front_mut().unwrap();
        let original_path = job.path.clone();
        let original_range = (job.first, job.last);
        let preset = OutputPreset {
            codec: Some(movie::Codec::Hevc),
            image_format: export::ImageFormat::Png8,
            keep_sequence: true,
            color_profile:Default::default(),
        };
        studio
            .ux
            .prefs
            .output_presets
            .insert("Client review".into(), preset);
        let saved = serde_json::to_vec(&studio.ux.prefs).unwrap();
        let reopened: ux::Preferences = serde_json::from_slice(&saved).unwrap();
        reopened.output_presets["Client review"].apply(job);
        assert!(job.movie && job.keep_sequence);
        assert_eq!(job.codec, movie::Codec::Hevc);
        assert_eq!(job.path, original_path);
        assert_eq!((job.first, job.last), original_range);
    }

    #[test]
    fn queue_codecs_round_trip_and_old_jobs_default_to_h264() {
        let job = QueuedRender {
            enabled: true,
            document: editor::demo(),
            revision: 0,
            path: std::env::temp_dir().join("unused-queue-codec-test"),
            first: 0,
            last: 2,
            movie: true,
            keep_sequence: true,
            codec: movie::Codec::Prores4444,
            conform_originals: true,
            delivery: None,
        };
        let mut encoded = serde_json::to_value(&job).unwrap();
        let reloaded: QueuedRender = serde_json::from_value(encoded.clone()).unwrap();
        assert_eq!(reloaded.codec, movie::Codec::Prores4444);
        assert!(reloaded.conform_originals);
        encoded.as_object_mut().unwrap().remove("codec");
        encoded.as_object_mut().unwrap().remove("conform_originals");
        let legacy: QueuedRender = serde_json::from_value(encoded).unwrap();
        assert_eq!(legacy.codec, movie::Codec::H264);
        assert!(!legacy.conform_originals);
        assert!(legacy.enabled);
    }
    #[test]
    fn high_precision_prores_delivery_choices_roundtrip_without_changing_legacy_defaults(){
        let mut s=studio();
        s.enqueue_composition();
        let job=s.alpha.queue.front_mut().unwrap();
        let original=job.document.composition().clone();
        assert_eq!(movie::Codec::ALL.len(),4);
        for c in [movie::Codec::Prores422High,movie::Codec::Prores4444High] {
            assert!(movie::Codec::DELIVERY_OPTIONS.contains(&c));
            let preset=OutputPreset{codec:Some(c),image_format:export::ImageFormat::Png8,keep_sequence:true,color_profile:Default::default()};
            let saved=serde_json::to_vec(&preset).unwrap();
            let decoded:OutputPreset=serde_json::from_slice(&saved).unwrap();
            decoded.apply(job);
            assert!(job.movie&&job.keep_sequence);
            assert_eq!(job.codec,c);
            assert_eq!(job.document.composition(),&original);
            assert!(job.codec.label().contains("high precision SDR"));
        }
    }
    #[test]
    fn display_p3_movie_preset_is_high_precision_only_and_roundtrips(){
        use aetherflow_headless::color_finishing::{self,OutputProfile};
        let mut s=studio();s.enqueue_composition();let job=s.alpha.queue.front_mut().unwrap();
        let original=job.document.composition().clone();
        for codec in movie::Codec::ALL {assert!(!OutputProfile::DisplayP3.supports_movie_codec(codec));}
        for codec in [movie::Codec::Prores422High,movie::Codec::Prores4444High]{
            assert!(OutputProfile::DisplayP3.supports_movie_codec(codec));
            let preset=OutputPreset{codec:Some(codec),image_format:export::ImageFormat::Png8,keep_sequence:false,color_profile:OutputProfile::DisplayP3};
            let saved=serde_json::to_vec(&preset).unwrap();let read:OutputPreset=serde_json::from_slice(&saved).unwrap();read.apply(job);
            assert_eq!(job.codec,codec);assert_eq!(color_finishing::output(&job.document),OutputProfile::DisplayP3);
            assert_eq!(job.document.composition(),&original);
        }
        assert!(!OutputProfile::Linear2020.supports_movie_codec(movie::Codec::Prores4444High));
    }
    #[test]
    fn main10_hdr_presets_require_matching_profile_without_mutating_authored_source(){
        use aetherflow_headless::color_finishing::{self,OutputProfile};
        let mut s=studio();s.enqueue_composition();let job=s.alpha.queue.front_mut().unwrap();
        let original=job.document.composition().clone();
        for (codec,profile) in [(movie::Codec::HevcPq,OutputProfile::Rec2020Pq),(movie::Codec::HevcHlg,OutputProfile::Rec2020Hlg)]{
            assert!(movie::Codec::DELIVERY_OPTIONS.contains(&codec));assert_eq!(codec.default_output_profile(),profile);
            assert!(OutputProfile::DELIVERY.contains(&profile));assert!(!OutputProfile::ALL.contains(&profile));
            assert!(profile.supports_movie_codec(codec));assert!(!profile.supports_movie_codec(movie::Codec::Hevc));
            assert!(!profile.supports_image(export::ImageFormat::Png16));
            let preset=OutputPreset{codec:Some(codec),image_format:export::ImageFormat::Png8,keep_sequence:true,color_profile:profile};
            let read:OutputPreset=serde_json::from_slice(&serde_json::to_vec(&preset).unwrap()).unwrap();read.apply(job);
            assert_eq!(job.codec,codec);assert_eq!(color_finishing::output(&job.document),profile);
            assert_eq!(job.document.composition(),&original);
            assert!(job.document.required_features.iter().any(|v|v==color_finishing::HDR_OUTPUT_FEATURE));
        }
        color_finishing::set_output(&mut job.document,OutputProfile::Legacy).unwrap();
        assert!(!job.document.required_features.iter().any(|v|v==color_finishing::HDR_OUTPUT_FEATURE));
    }
    #[test]
    fn viewer_scrubber_drags_and_clamps_without_document_edits() {
        let ctx = egui::Context::default();
        let mut frame = 0;
        let run = |frame: &mut i64, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600., 80.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    scrub_strip(ui, frame, 99, 24., false);
                },
            );
            out.textures_delta.clear();
            out
        };
        let output = run(&mut frame, vec![]);
        let rect = output
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Rect(r) = &s.shape {
                    (r.rect.width() > 300.).then_some(r.rect)
                } else {
                    None
                }
            })
            .unwrap();
        let a = egui::pos2(rect.left() + rect.width() * 0.25, rect.center().y);
        let b = egui::pos2(rect.left() + rect.width() * 0.8, rect.center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut frame,
            vec![egui::Event::PointerMoved(a), button(a, true)],
        );
        assert!(
            (frame - 25).abs() <= 1,
            "playhead must snap on pointer down"
        );
        run(&mut frame, vec![egui::Event::PointerMoved(b)]);
        assert!((frame - 79).abs() <= 1);
        run(&mut frame, vec![button(b, false)]);
        assert!((frame - 79).abs() <= 1);
    }
    #[test]
    fn item_viewer_trim_handles_stay_visible_and_drag_without_scrubbing() {
        let ctx = egui::Context::default();
        let mut frame = 40;
        let mut range = (0, 100);
        let run = |frame: &mut i64, range: &mut (i64, i64), events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600., 80.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    scrub_strip_with_range(ui, frame, 100, 24., false, true, &[], Some(range));
                },
            );
            out.textures_delta.clear();
            out
        };
        let output = run(&mut frame, &mut range, vec![]);
        let ruler = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(r) if r.fill == Color32::from_rgb(20, 23, 29) => Some(r.rect),
                _ => None,
            })
            .unwrap();
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape, egui::Shape::Rect(r)
                if r.fill == Color32::from_rgb(50, 84, 105) && r.rect.width() == ruler.width()
        )));
        let point = |x| egui::pos2(x, ruler.bottom() - 5.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for (start, end, expected) in [
            (
                point(ruler.left() + 5.),
                point(ruler.left() + ruler.width() * 0.2),
                (20, 100),
            ),
            (
                point(ruler.right() - 5.),
                point(ruler.left() + ruler.width() * 0.7),
                (20, 70),
            ),
        ] {
            for events in [
                vec![egui::Event::PointerMoved(start), button(start, true)],
                vec![egui::Event::PointerMoved(end)],
                vec![button(end, false)],
            ] {
                run(&mut frame, &mut range, events);
            }
            assert_eq!(range, expected);
            assert_eq!(frame, 40);
        }
    }
    #[test]
    #[ignore = "explicit native-Metal offscreen screenshot of real shape widgets"]
    fn capture_shape_toolbar_and_contents_widgets() {
        use aetherflow_headless::shape_contents::{self as contents, Operator};
        let directory = std::path::PathBuf::from(std::env::var_os("AFS_SHAPE_PROOF_DIR").expect("explicit shape proof directory"));
        assert!(directory.is_absolute());
        std::fs::create_dir_all(&directory).unwrap();
        let mut studio = studio();
        let ctx = property_ui_capture::capture_context();
        let frame = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut input = property_ui_capture::capture_raw_input(900, 320, 2.);
            input.events = events;
            ctx.run_ui(input, |ui| studio.toolbar(ui, &ctx))
        };
        let mut output = frame(&mut studio, vec![]);
        output.append(frame(&mut studio, vec![]));
        let position = ctx.data(|data| data.get_temp::<Rect>(egui::Id::new("shape-toolbar-rect")).unwrap()).center();
        for pressed in [true, false] {
            output.append(frame(&mut studio, vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton { pos: position, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE },
            ]));
        }
        output.append(frame(&mut studio, vec![]));
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "3D Primitives")));
        property_ui_capture::render_full_output_to_png(&ctx, output, 900, 320, &directory.join("Shape-Toolbar-offscreen.png"));

        let (mut doc, source, _) = contents::create_item_layer(&studio.session.snapshot().document, false).unwrap();
        let geometry = doc.assets.iter_mut().find(|a| a.id == source).unwrap().path_geometry.as_mut().unwrap();
        contents::append_modifier(geometry, Operator::Transform {
            anchor: [40., 40.], offset: [15., 0.], scale: [1.5, 0.75], rotation: 20.,
        });
        contents::append_modifier(geometry, Operator::Trim { start: 10., end: 80., offset: 0. });
        studio.replace_project(doc);
        let ctx = property_ui_capture::capture_context();
        let output = ctx.run_ui(property_ui_capture::capture_raw_input(360, 510, 2.), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                studio.shape_contents_controls(ui, &source);
            });
        });
        property_ui_capture::render_full_output_to_png(&ctx, output, 360, 510, &directory.join("Shape-Contents-offscreen.png"));
    }

    #[test]
    fn shapes_toolbar_menu_draws_native_2d_item_and_adds_native_3d_primitive() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        s.select_layer(&before.composition().layer_order[0]);
        let mut menu_rect = Rect::NOTHING;
        let frame = |s: &mut Studio, events: Vec<egui::Event>, rect: &mut Rect| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480., 480.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            *rect = s.shapes_toolbar_menu(ui, &ctx);
                        });
                    });
                },
            );
            output.textures_delta.clear();
            output
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |s: &mut Studio, pos, rect: &mut Rect| {
            frame(s, vec![egui::Event::PointerMoved(pos), button(pos, true)], rect);
            frame(s, vec![button(pos, false)], rect);
            frame(s, vec![], rect)
        };
        let label = |output: &egui::FullOutput, name: &str| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == name => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            }).unwrap_or_else(|| panic!("missing Shapes dropdown label {name}"))
        };
        frame(&mut s, vec![], &mut menu_rect);
        frame(&mut s, vec![], &mut menu_rect);
        let at = menu_rect.center();
        let open = click(&mut s, at, &mut menu_rect);
        let _ = label(&open, "2D Shapes");
        let _ = label(&open, "3D Primitives");
        let _ = label(&open, "Mask Tools");
        click(&mut s, label(&open, "Ellipse"), &mut menu_rect);
        assert!(s.alpha.tool == Tool::Ellipse && s.alpha.shape_draw_item);
        assert!(!s.selected.is_empty(), "create shape even with existing selection");
        let viewer = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480., 480.));
        let start = egui::pos2(40., 50.);
        let end = egui::pos2(180., 140.);
        for events in [
            vec![egui::Event::PointerMoved(start), button(start, true)],
            vec![egui::Event::PointerMoved(end)],
            vec![button(end, false)],
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(viewer), events, ..Default::default() },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        s.viewer_tool_events(ui, &ctx, viewer, 1.);
                    });
                },
            );
            output.textures_delta.clear();
        }
        let shaped = s.session.snapshot().document;
        let layer = s.layer().unwrap();
        let shape = shaped.assets.iter().find(|a| layer.source.as_ref() == Some(&a.id)).unwrap();
        assert_eq!(shape.kind, "shape");
        assert_eq!(shape.size, [140., 90.]);
        assert_eq!(shape.path_geometry.as_ref().unwrap().points.len(), 12);
        assert_eq!(layer.position, [110., 95.]);
        assert!(layer.masks.is_empty() && !layer.scene_3d);
        assert_eq!(shaped.composition().layers.len(), before.composition().layers.len() + 1);
        assert_eq!(Document::parse(&shaped.serialize().unwrap()).unwrap(), shaped);

        frame(&mut s, vec![], &mut menu_rect);
        let at = menu_rect.center();
        let open = click(&mut s, at, &mut menu_rect);
        click(&mut s, label(&open, "Sphere"), &mut menu_rect);
        let combined = s.session.snapshot().document;
        let layer = s.layer().unwrap();
        let sphere = combined.assets.iter().find(|a| layer.source.as_ref() == Some(&a.id)).unwrap();
        assert_eq!(sphere.kind, "mesh");
        assert_eq!(sphere.primitive.as_ref().unwrap().kind, "sphere");
        assert!(layer.scene_3d && layer.object_transform.is_some());
        let pose=layer.object_transform.as_ref().unwrap();
        assert_eq!(pose.rotation,[0.;3]);assert_eq!(pose.scale,[1.;3]);assert!(layer.tracks.is_empty());
        assert_eq!(combined.composition().layers.len(), shaped.composition().layers.len() + 1);
        assert_eq!(Document::parse(&combined.serialize().unwrap()).unwrap(), combined);
        frame(&mut s, vec![], &mut menu_rect);
        let at=menu_rect.center();let open=click(&mut s,at,&mut menu_rect);
        click(&mut s,label(&open,"Cube"),&mut menu_rect);
        let cube_doc=s.session.snapshot().document;let cube=s.layer().unwrap();let pose=cube.object_transform.as_ref().unwrap();
        assert_eq!(pose.rotation,[0.;3]);assert_eq!(pose.scale,[1.;3]);assert!(cube.tracks.is_empty());
        assert_eq!(Document::parse(&cube_doc.serialize().unwrap()).unwrap(),cube_doc);
        s.history(false);assert_eq!(s.session.snapshot().document,combined);
        frame(&mut s, vec![], &mut menu_rect);
        let at=menu_rect.center();let open=click(&mut s,at,&mut menu_rect);
        click(&mut s,label(&open,"3D Curve"),&mut menu_rect);
        let with_curve=s.session.snapshot().document;let guide=s.layer().unwrap();
        assert!(guide.scene_3d&&guide.spatial_coordinates);
        let curve=aetherflow_headless::curve3d::get(&with_curve,&guide).unwrap();
        assert_eq!(curve,aetherflow_headless::curve3d::Curve::default());
        assert!(aetherflow_headless::mograph3d::guide(&with_curve,with_curve.composition(),&guide.id).is_some());
        assert_eq!(with_curve.composition().layers.len(),combined.composition().layers.len()+1);
        assert_eq!(Document::parse(&with_curve.serialize().unwrap()).unwrap(),with_curve);
        s.history(false);assert_eq!(s.session.snapshot().document,combined);
        s.history(false);
        assert_eq!(s.session.snapshot().document, shaped);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }

    #[test]
    fn shape_and_mask_are_separate_atomic_undo_steps() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        s.deselect_layers();
        s.alpha.tool = Tool::Ellipse;
        s.draw_geometry([10., 10.], [100., 90.]);
        let shape = s.session.snapshot().document;
        assert_eq!(shape.assets.len(), before.assets.len() + 1);
        let source = shape
            .assets
            .iter()
            .find(|a| Some(&a.id) == s.layer().unwrap().source.as_ref())
            .unwrap();
        assert_eq!(source.shape, s.layer().unwrap().shape);
        let reopened = Document::parse(&shape.serialize().unwrap()).unwrap();
        let (
            copy,
            Command::ReplaceDocument {
                document: instanced,
            },
        ) = editor::instance_at(&reopened, &source.id, 0).unwrap()
        else {
            panic!("instance document");
        };
        assert_eq!(
            instanced
                .composition()
                .layers
                .iter()
                .find(|l| l.id == copy)
                .unwrap()
                .shape,
            source.shape
        );
        assert_eq!(
            shape.composition().layers.len(),
            before.composition().layers.len() + 1
        );
        s.alpha.tool = Tool::Rectangle;
        s.draw_geometry([10., 10.], [50., 90.]);
        assert_eq!(s.layer().unwrap().masks.len(), 1);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, shape);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn masked_adjustment_native_rectangle_gesture_roundtrips_and_undoes() {
        let mut s = studio();
        s.add_adjustment_layer();
        assert_eq!(s.layer().unwrap().kind, "adjustment");
        let before = s.session.snapshot().document;
        let ctx = egui::Context::default();
        let input = |events| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(650.,450.))),
            events,
            ..Default::default()
        };
        let view = Rect::from_min_size(egui::pos2(30.,30.),egui::vec2(500.,300.));
        s.ux.viewer_rect = Some(view);
        s.alpha.tool = Tool::Rectangle;
        let draw = |s: &mut Studio, events| {
            let mut output = ctx.run_ui(input(events), |ui| s.viewer_tool_events(ui,&ctx,view,1.));
            output.textures_delta.clear();
        };
        draw(&mut s, vec![]);
        let start = egui::pos2(80.,80.);
        let end = egui::pos2(160.,140.);
        let button = |pos,pressed| egui::Event::PointerButton {
            pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        draw(&mut s,vec![egui::Event::PointerMoved(start),button(start,true)]);
        draw(&mut s,vec![egui::Event::PointerMoved(end)]);
        draw(&mut s,vec![button(end,false)]);
        let layer = s.layer().unwrap();
        assert_eq!(layer.masks.len(),1);
        assert_eq!(layer.masks[0].shape.kind,"rectangle");
        assert!(layer.masks[0].id.is_some());
        let after = s.session.snapshot().document;
        assert!(after.required_features.iter().any(|f|f=="masked-adjustment-layers.v1"));
        let reopened = Document::parse(&after.serialize().unwrap()).unwrap();
        assert_eq!(reopened,after);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,before);
        s.session.redo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,after);
    }

    #[test]
    fn ellipse_mask_overlay_preserves_bounds_outside_layer() {
        let shape = aetherflow_headless::document::Shape {
            kind: "ellipse".into(),
            points: vec![[-20., 15.], [80., 115.]],
        };
        let outline = mask_outline_points(&shape);
        assert_eq!(outline.len(), 64);
        assert!((outline.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min) + 20.).abs() < 1e-9);
        assert!(
            (outline
                .iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max)
                - 80.)
                .abs()
                < 1e-9
        );
        assert!(outline.iter().any(|point| point[0] < 0.));
        assert!(outline.iter().any(|point| point[1] > 100.));
    }
    #[test]
    fn mask_canvas_outline_uses_evaluated_path_at_current_time() {
        use aetherflow_headless::document::{Key, Shape, Time, Track};

        let mut layer = editor::blank().composition().layers[0].clone();
        let mut mask = mask_fixture("Animated outline");
        mask.id = Some("animated-outline".into());
        mask.shape = Shape {
            kind: "bezier".into(),
            points: vec![
                [0., 0.],
                [0., 0.],
                [5., 0.],
                [15., 0.],
                [20., 0.],
                [20., 0.],
            ],
        };
        let start = mask.shape.clone();
        let end = Shape {
            kind: "bezier".into(),
            points: start
                .points
                .iter()
                .map(|point| [point[0] + 80., point[1] + 35.])
                .collect(),
        };
        let id = mask.id.clone().unwrap();
        layer.masks = vec![mask];
        layer.tracks.push(Track {
            property: aetherflow_headless::mask_animation::property(&id, "path"),
            interpolation: "linear".into(),
            keys: vec![
                Key {
                    tangents: None,
                    time: Time::new(0, 1).unwrap(),
                    value: aetherflow_headless::mask_animation::path_value(&start).unwrap(),
                },
                Key {
                    tangents: None,
                    time: Time::new(1, 1).unwrap(),
                    value: aetherflow_headless::mask_animation::path_value(&end).unwrap(),
                },
            ],
        });

        let base = mask_outline_points(&layer.masks[0].shape);
        let sampled_shapes = evaluated_mask_shapes_at_time(&layer, Time::new(1, 1).unwrap())
            .unwrap()
            .unwrap();
        let sampled = mask_outline_points(&sampled_shapes[0]);
        assert_ne!(sampled, base);
        assert!((sampled[0][0] - base[0][0] - 80.).abs() < 1e-9);
        assert!((sampled[0][1] - base[0][1] - 35.).abs() < 1e-9);

        let midpoint_shapes = evaluated_mask_shapes_at_time(&layer, Time::new(1, 2).unwrap())
            .unwrap()
            .unwrap();
        let midpoint = mask_outline_points(&midpoint_shapes[0]);
        assert!((midpoint[0][0] - base[0][0] - 40.).abs() < 1e-9);
        assert!((midpoint[0][1] - base[0][1] - 17.5).abs() < 1e-9);

        let mut static_layer = layer.clone();
        static_layer.tracks.clear();
        assert!(
            evaluated_mask_shapes_at_time(&static_layer, Time::new(1, 2).unwrap())
                .unwrap()
                .is_none()
        );

        static_layer.tracks.push(Track {
            property: aetherflow_headless::mask_animation::property(&id, "opacity"),
            interpolation: "linear".into(),
            keys: vec![Key {
                tangents: None,
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!(0.5),
            }],
        });
        assert!(
            evaluated_mask_shapes_at_time(&static_layer, Time::new(1, 2).unwrap())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn fast_floating_panel_drag_is_not_lost() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let mut rect = Rect::NOTHING;
        let mut draw = |s: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |_ui| {
                    let r = s
                        .floating("Project", [260., 300.])
                        .show(&ctx, |ui| {
                            ui.label("Project");
                        })
                        .unwrap();
                    rect = r.response.rect;
                    s.floating_events(&ctx, "Project", &r.response);
                },
            );
            output.textures_delta.clear();
            rect
        };
        let r = draw(&mut s, vec![]);
        let start = r.min + egui::vec2(70., 12.);
        let end = start + egui::vec2(180., 65.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(
            &mut s,
            vec![
                egui::Event::PointerMoved(start),
                button(start, true),
                egui::Event::PointerMoved(end),
                button(end, false),
            ],
        );
        assert_eq!(
            s.alpha.panel_positions["Project"],
            r.min + egui::vec2(180., 65.)
        );
        assert!(s.alpha.panel_drag.is_none());
    }
    #[test]
    fn queue_renders_two_immutable_snapshots_in_order() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let root = std::env::temp_dir().join(format!("afs-alpha-queue-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut d = editor::blank();
        d.composition_mut().width = 4;
        d.composition_mut().height = 4;
        for i in 0..2 {
            let path = root.join(format!("job-{i}"));
            s.alpha.queue.push_back(QueuedRender {
                enabled: true,
                document: d.clone(),
                revision: i,
                path,
                first: 0,
                last: 1,
                movie: false,
                keep_sequence: true,
                codec: movie::Codec::default(),
                conform_originals: false,
                delivery: None,
            });
        }
        let mut disabled = s.alpha.queue[0].clone();
        disabled.enabled = false;
        disabled.path = root.join("disabled");
        s.alpha.queue.push_front(disabled);
        s.alpha.queue_running = true;
        let start = Instant::now();
        while s.alpha.queue_running || s.export_job.is_some() {
            s.poll_export(&ctx);
            s.run_queue(&ctx);
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(s.alpha.render_history.len(), 2);
        assert_eq!(s.alpha.queue.len(), 1);
        assert!(!root.join("disabled").exists());
        for i in 0..2 {
            assert!(root.join(format!("job-{i}/frame-000001.png")).exists());
            assert!(s.alpha.render_history[i].1.contains("complete"));
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Shared composition-level renderer controls; no nonfunctional effect toggles.
pub(super) fn render_engine_properties(
    ui: &mut egui::Ui,
    samples: &mut u32,
    settings: &mut aetherflow_headless::scene_render_settings::Settings,
) -> bool {
    render_engine_properties_impl(ui,samples,settings,None)
}
pub(super) fn render_engine_properties_draft(
    ui:&mut egui::Ui,samples:&mut u32,
    settings:&mut aetherflow_headless::scene_render_settings::Settings,
    sections:&mut [bool;7],
)->bool{
    render_engine_properties_impl(ui,samples,settings,Some(sections))
}
fn render_engine_properties_impl(
    ui:&mut egui::Ui,samples:&mut u32,
    settings:&mut aetherflow_headless::scene_render_settings::Settings,
    mut sections:Option<&mut [bool;7]>,
)->bool{
    use super::workspace::{effect_section_body, group_header,draft_group_header};
    let draft=sections.is_some();
    let mut section_index=0;
    let mut header=|ui:&mut egui::Ui,label:&str,default:bool|{
        let index=section_index;
        section_index+=1;
        if let Some(sections)=sections.as_deref_mut(){
            draft_group_header(ui,label,&mut sections[index])
        }else{group_header(ui,None,label,default,false)}
    };
    use aetherflow_headless::scene_render_settings::Passes;
    let old = (*samples, *settings);
    if draft {ui.strong("Render Engine Properties");}
    if header(ui, "Renderer / Quality", true) {
        effect_section_body(ui, |ui| {
            use aetherflow_headless::scene_render_settings::Engine;
            let choice=egui::ComboBox::from_id_salt("composition-render-engine").selected_text(settings.engine.label()).show_ui(ui,|ui|{
                for engine in [Engine::Advanced3d,Engine::FastRaster] {
                    let option=ui.selectable_value(&mut settings.engine,engine,engine.label());
                    #[cfg(test)]
                    ui.data_mut(|d|d.insert_temp(egui::Id::new(("composition-render-engine-option",engine.label())),option.rect));
                    #[cfg(not(test))] let _=option;
                }
            });
            #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new("composition-render-engine-select"),choice.response.rect));
            #[cfg(not(test))] let _=choice;
            scene_quality(ui, samples);
            ui.small("Native GPU vector/compositing and 3D raster. Antialiasing applies to preview and final.");
        });
    }
    fn pair(ui: &mut egui::Ui, label: &str, a: &mut bool, b: &mut bool) {
        ui.label(label);
        ui.horizontal_wrapped(|ui| {
            let preview=ui.checkbox(a, "Preview");
            let final_render=ui.checkbox(b, "Final");
            #[cfg(test)] ui.ctx().data_mut(|d|{
                d.insert_temp(egui::Id::new(("render-pass-control",label,"Preview")),preview.rect);
                d.insert_temp(egui::Id::new(("render-pass-control",label,"Final")),final_render.rect);
            });
            #[cfg(test)] if label=="Mapped secondary materials + text shadows" || label=="Diffuse GI" {
                ui.ctx().data_mut(|d|{let name=if label=="Diffuse GI"{"artist-gi-enable"}else{"mapped-secondary-control"};d.insert_temp(egui::Id::new((name,"Preview")),preview.rect);d.insert_temp(egui::Id::new((name,"Final")),final_render.rect);});
            }
            #[cfg(not(test))] let _=(preview,final_render);
        });
    }
    if settings.engine==aetherflow_headless::scene_render_settings::Engine::FastRaster {
        ui.strong("Fast Raster · compatible native rendering");
        ui.small("2D vector, animation, compositing, direct-lit 3D geometry and image-based environment. No traced scene lighting or optics. Native feature admission still applies.");
        pair(ui,"Direct surface lights",&mut settings.preview.direct_lights,&mut settings.final_render.direct_lights);
        pair(ui,"Environment diffuse light",&mut settings.preview.environment_diffuse,&mut settings.final_render.environment_diffuse);
        pair(ui,"Environment reflections (image-based)",&mut settings.preview.environment_reflections,&mut settings.final_render.environment_reflections);
        ui.separator();
        ui.strong("Inactive in Fast Raster — saved for Advanced 3D");
        let mut p=settings.preview;let mut f=settings.final_render;
        ui.add_enabled_ui(false,|ui|{
            pair(ui,"Direct surface shadows",&mut p.direct_shadows,&mut f.direct_shadows);
            pair(ui,"Diffuse GI",&mut p.diffuse_bounce,&mut f.diffuse_bounce);
            pair(ui,"Geometry ambient occlusion",&mut p.geometry_ao,&mut f.geometry_ao);
            pair(ui,"Traced scene reflections",&mut p.scene_reflections,&mut f.scene_reflections);
            pair(ui,"Traced scene refraction",&mut p.scene_refraction,&mut f.scene_refraction);
            pair(ui,"Surface transmission",&mut p.background_transmission,&mut f.background_transmission);
            ui.label("Camera depth of field (inactive; camera settings preserved)");
            ui.label(format!("Saved GI paths: Preview {} · Final {}",p.diffuse_path_samples,f.diffuse_path_samples));
            ui.label("Subsurface scattering, mapped secondary rays and their advanced sampling controls");
        });
        ui.small("Switch back to Advanced 3D to restore these values. No graph nodes or material settings are removed or manually muted.");
        return old != (*samples,*settings);
    }
    let Passes { bounded_scene_dispatch:p_bounded_dispatch,wavefront_diffuse_gi:p_wavefront,wavefront_banded_residency:p_banded,local_opaque_shadow_acceleration:p_local_shadow,diffuse_path_samples:p_diffuse_paths,diffuse_gi_denoise:p_gi_denoise,directional_diffuse_transport:p_directional_diffuse,mapped_secondary:p_mapped_secondary,lens:p_lens, diffuse_bounce:p_bounce, diffuse_bounce_depth:p_depth, transport_samples:p_transport, direct_lights: p_l, direct_shadows: p_s, environment_diffuse: p_d,
        environment_reflections: p_r, background_transmission: p_t, geometry_ao:p_ao, scene_reflections:p_scene_reflections, reflection_samples:p_reflection_samples, reflection_denoise:p_reflection_denoise, scene_refraction:p_refraction, ao_radius:p_radius, ao_samples:p_samples } = &mut settings.preview;
    let Passes { bounded_scene_dispatch:f_bounded_dispatch,wavefront_diffuse_gi:f_wavefront,wavefront_banded_residency:f_banded,local_opaque_shadow_acceleration:f_local_shadow,diffuse_path_samples:f_diffuse_paths,diffuse_gi_denoise:f_gi_denoise,directional_diffuse_transport:f_directional_diffuse,mapped_secondary:f_mapped_secondary,lens:f_lens, diffuse_bounce:f_bounce, diffuse_bounce_depth:f_depth, transport_samples:f_transport, direct_lights: f_l, direct_shadows: f_s, environment_diffuse: f_d,
        environment_reflections: f_r, background_transmission: f_t, geometry_ao:f_ao, scene_reflections:f_scene_reflections, reflection_samples:f_reflection_samples, reflection_denoise:f_reflection_denoise, scene_refraction:f_refraction, ao_radius:f_radius, ao_samples:f_samples } = &mut settings.final_render;
    if header(ui,"Depth of field quality",false){
        effect_section_body(ui,|ui|{
            ui.small("Camera Properties own Depth of field, aperture and focus. These sample budgets limit native finite-aperture rendering quality; each sample renders the entire 3D group.");
            for (name,lens) in [("Preview",p_lens),("Final",f_lens)]{
                ui.strong(name);
                if lens.radius!=0{ui.small("Legacy lens values retained for cameras with no explicit override.");}
                ui.label("Lens samples");
                egui::ComboBox::from_id_salt(("lens_samples",name)).selected_text(lens.samples.to_string()).show_ui(ui,|ui|{
                    for v in [2,4,8,16]{ui.selectable_value(&mut lens.samples,v,v.to_string());}
                });
            }
        });
    }
    if header(ui, "Lighting & Shadows", true) {
        effect_section_body(ui, |ui| {
            pair(ui, "Direct surface lights", p_l, f_l);
            pair(ui, "Direct surface shadows", p_s, f_s);
            pair(ui,"Diffuse GI",p_bounce,f_bounce);
            // A quality choice controls only the real native independent GI
            // path counts. Derive the label from the authored values, never
            // write a preset on opening or drawing an old project.
            let presets=[("Draft",4u32,16u32),("Balanced",8,32),("High",16,64),("Maximum",32,128),("Legacy (shared samples)",0,0)];
            let active=presets.iter().find(|(_,p,f)|(*p,*f)==(*p_diffuse_paths,*f_diffuse_paths))
                .map(|(label,_,_)|*label).unwrap_or("Custom");
            ui.label("GI sampling quality");
            let chooser=egui::ComboBox::from_id_salt("artist-gi-quality").selected_text(active)
                .show_ui(ui,|ui|{
                    for (label,p,f) in presets {
                        let option=ui.selectable_label((*p_diffuse_paths,*f_diffuse_paths)==(p,f),label)
                            .on_hover_text(if p==0{"Inherit shared transport samples".to_owned()}else{format!("Preview {p} / Final {f} independent light paths per sample")});
                        #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new(("artist-gi-quality-option",label)),option.rect));
                        if option.clicked(){*p_diffuse_paths=p;*f_diffuse_paths=f;}
                    }
                });
            #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new("artist-gi-quality-select"),chooser.response.rect));
            #[cfg(not(test))] let _=chooser;
            ui.small("Higher quality reduces GI sampling grain at increased render time.");
            let expert=egui::CollapsingHeader::new("Expert lighting settings")
                .id_salt("expert-lighting-settings").default_open(false).show(ui,|ui|{
                    ui.small("Existing custom values are retained. Quality changes only independent GI path counts; depth, transport, reconstruction and secondary materials stay as authored.");
                    pair(ui,"Directional diffuse transport",p_directional_diffuse,f_directional_diffuse);
                    pair(ui,"Diffuse GI reconstruction",p_gi_denoise,f_gi_denoise);
                    ui.small("Only diffuse GI residual is exchanged between compatible guides. Cannot combine with active reflection denoise on the same pass.");
                    ui.small("Corrects angle-dependent diffuse energy and guards secondary ray origins. Does not denoise or clip GI.");
                    pair(ui,"Mapped secondary materials + text shadows",p_mapped_secondary,f_mapped_secondary);
                    for (label,enabled,depth) in [("Preview",*p_bounce,p_depth),("Final",*f_bounce,f_depth)] {
                        ui.add_enabled_ui(enabled, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(format!("{label} bounce depth"));
                                for value in 1..=3 {
                                    let response=ui.selectable_value(depth,value,value.to_string());
                                    response.clone().on_hover_text("Maximum diffuse bounces per path. Additional bounces increase color bleeding and render time.");
                                    #[cfg(test)]
                                    ui.data_mut(|data|data.insert_temp(egui::Id::new(("diffuse-depth",label,value)),response.rect));
                                }
                            });
                        });
                    }
                    ui.small("Depth sets how far light travels. Transport samples control noise. Moving previews use one bounce and refining previews use up to two.");
                    ui.small("Transport samples affect Area lights, subsurface, rough entry and diffuse bounce when GI paths inherit.");
                    for (name,count) in [("Preview",p_diffuse_paths),("Final",f_diffuse_paths)]{
                        ui.label(format!("{name} independent GI paths"));
                        egui::ComboBox::from_id_salt(("diffuse_path_samples",name)).selected_text(if *count==0 {"Inherit (legacy)".to_string()}else{count.to_string()}).show_ui(ui,|ui|{
                            for v in [0,1,2,4,8,16,32,64,128]{ui.selectable_value(count,v,if v==0 {"Inherit (legacy)".to_string()}else{v.to_string()});}
                        });
                    }
                    ui.small("Independent GI paths use a nested low-discrepancy stream; higher budgets retain earlier samples without increasing Area/SSS ray counts.");
                    for (name,count) in [("Preview",p_transport),("Final",f_transport)] {
                        ui.label(format!("{name} transport samples"));
                        egui::ComboBox::from_id_salt(("transport_samples",name)).selected_text(count.to_string()).show_ui(ui,|ui|{
                            for v in [1,4,9,16] {ui.selectable_value(count,v,v.to_string());}
                        });
                    }
                });
            #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new("expert-lighting-header"),expert.header_response.rect));
            #[cfg(not(test))] let _=expert;
            ui.small("Shadows also require an enabled light and caster/receiver materials.");
            // Qualification switches are not artist lighting controls. Keep
            // historical explicit opt-in values intact and only normalize
            // dependencies following an actual diagnostic edit.
            egui::CollapsingHeader::new("Developer renderer diagnostics")
                .id_salt("renderer-diagnostics").default_open(false).show(ui,|ui|{
                    ui.small("Legacy qualification switches. Existing projects retain their exact authored settings. These are not lighting quality controls.");
                    let old=(*p_bounded_dispatch,*f_bounded_dispatch,*p_wavefront,*f_wavefront,*p_banded,*f_banded);
                    pair(ui,"Bounded GPU scene dispatch",p_bounded_dispatch,f_bounded_dispatch);
                    if old.0&&!*p_bounded_dispatch{*p_wavefront=false;*p_banded=false;}
                    if old.1&&!*f_bounded_dispatch{*f_wavefront=false;*f_banded=false;}
                    ui.label("Wavefront diffuse GI");
                    ui.horizontal_wrapped(|ui|{
                        ui.add_enabled(*p_bounded_dispatch,egui::Checkbox::new(p_wavefront,"Preview"));
                        ui.add_enabled(*f_bounded_dispatch,egui::Checkbox::new(f_wavefront,"Final"));
                    });
                    if old.2&&!*p_wavefront{*p_banded=false;}
                    if old.3&&!*f_wavefront{*f_banded=false;}
                    ui.label("Banded GI memory");
                    ui.horizontal_wrapped(|ui|{
                        ui.add_enabled(*p_wavefront,egui::Checkbox::new(p_banded,"Preview"));
                        ui.add_enabled(*f_wavefront,egui::Checkbox::new(f_banded,"Final"));
                    });
                    pair(ui,"Local opaque shadow acceleration",p_local_shadow,f_local_shadow);
                    ui.small("Backend admission, exact fallback, and project-specific performance qualification still apply.");
                });
        });
    }
    if header(ui, "Ambient Occlusion", true) {
        effect_section_body(ui, |ui| {
            pair(ui, "Geometry ambient occlusion", p_ao, f_ao);
            for (name, radius, samples) in [("Preview",p_radius,p_samples),("Final",f_radius,f_samples)] {
                ui.strong(name);
                ui.label("Radius (scene units)");
                ui.add(egui::DragValue::new(radius).range(1..=5000));
                ui.label("Hemisphere samples");
                egui::ComboBox::from_id_salt(("ao_samples",name)).selected_text(samples.to_string()).show_ui(ui,|ui|{
                    for v in [4,8,16,32] {ui.selectable_value(samples,v,v.to_string());}
                });
            }
            ui.small("Real opaque geometry occludes ambient and diffuse environment light. Not a screen-space filter.");
        });
    }
    if header(ui, "Environment", true) {
        effect_section_body(ui, |ui| {
            pair(ui, "Environment diffuse light", p_d, f_d);
            pair(ui, "Environment reflections", p_r, f_r);
            ui.small("Environment map reflections, not reflections of other scene objects.");
        });
    }
    if header(ui, "Scene Reflections", true) {
        effect_section_body(ui, |ui| {
            pair(ui,"PBR scene reflections",p_scene_reflections,f_scene_reflections);
            pair(ui,"Guided rough reflection denoise",p_reflection_denoise,f_reflection_denoise);
            ui.small("Filters rough specular only with surface depth, normal and material guards; sharp reflection and other lighting remain untouched.");
            for (name,samples) in [("Preview",p_reflection_samples),("Final",f_reflection_samples)] {
                ui.label(format!("{name} glossy ray samples"));
                egui::ComboBox::from_id_salt(("scene_reflection_samples",name)).selected_text(samples.to_string()).show_ui(ui,|ui|{
                    for &v in if name=="Final" {&[4,8,16,32,64,128,256][..]}else{&[4,8,16,32][..]} {ui.selectable_value(samples,v,v.to_string());}
                });
            }
            ui.small("Higher final ray counts reduce sampling grain at increased render time.");
            ui.small("Single bounce. Material roughness shapes GGX ray spread; metallic, IOR/Fresnel and normal/data maps shape response. Legacy opaque RGB hits, or opt-in mapped secondary for certified opaque UV mapped PBR and mapped text casters. Unsupported alpha/materials remain blocked or fall back. Diffuse bounce is a separate lighting pass.");
        });
    }
    if header(ui, "Transparency / Transmission", true) {
        effect_section_body(ui, |ui| {
            pair(ui, "Surface transmission (legacy background)", p_t, f_t);
            pair(ui, "Traced scene refraction (closed dielectric)", p_refraction, f_refraction);
            ui.small("Traced entry/exit through native dielectric solids, including tangent normal maps and bounded internal reflection. Rough entry samples only the front interface. No nested media or caustics. Open/displaced/imported media retain legacy transmission. Alpha is unchanged.");
        });
    }
    old != (*samples, *settings)
}


#[test]
fn optics_engine_draft_draws_all_sections_without_mutation(){
    let ctx=egui::Context::default();
    let mut settings=aetherflow_headless::scene_render_settings::Settings::default();
    settings.final_render.lens.radius=8;
    settings.final_render.diffuse_bounce=true;
    let before=settings;
    let mut samples=4;
    let mut sections=[true;7];
    let _=ctx.run_ui(egui::RawInput{
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,3500.))),..Default::default()
    }, |root|{
        egui::CentralPanel::default().show(root,|ui|{
            render_engine_properties_draft(ui,&mut samples,&mut settings,&mut sections);
        });
    });
    assert_eq!(settings,before);
}

#[test]
fn gi_depth_controls_independently_edit_both_passes() {
    let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
    let mut settings=aetherflow_headless::scene_render_settings::Settings::default();
    settings.preview.diffuse_bounce=true;
    settings.final_render.diffuse_bounce=true;
    settings.preview.transport_samples=4;
    settings.final_render.transport_samples=16;
    let draw=|settings:&mut aetherflow_headless::scene_render_settings::Settings,events|{
        let mut sections=[false;7];sections[2]=true;
        let mut samples=1;
        let _=ctx.run_ui(egui::RawInput{
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(480.,1800.))),events,..Default::default()
        },|root|{
            egui::CentralPanel::default().show(root,|ui|{
                render_engine_properties_draft(ui,&mut samples,settings,&mut sections);
            });
        });
    };
    draw(&mut settings,vec![]);draw(&mut settings,vec![]);
    let expert=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("expert-lighting-header"))).unwrap().center();
    let click_expert=|pressed|egui::Event::PointerButton{pos:expert,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
    draw(&mut settings,vec![egui::Event::PointerMoved(expert),click_expert(true)]);
    draw(&mut settings,vec![click_expert(false)]);
    for _ in 0..12 {draw(&mut settings,vec![]);}
    for (label,value) in [("Preview",2u32),("Final",3)]{
        draw(&mut settings,vec![]);
        draw(&mut settings,vec![]);
        let pos=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("diffuse-depth",label,value)))).unwrap().center();
        let click=|pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(&mut settings,vec![egui::Event::PointerMoved(pos),click(true)]);
        draw(&mut settings,vec![click(false)]);
    }
    assert_eq!((settings.preview.diffuse_bounce_depth,settings.final_render.diffuse_bounce_depth),(2,3));
    assert_eq!((settings.preview.transport_samples,settings.final_render.transport_samples),(4,16));
}

#[test]
fn mapped_secondary_engine_controls_independent_preview_final(){
    let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);let mut settings=aetherflow_headless::scene_render_settings::Settings::default();
    let before=settings;
    let draw=|settings:&mut aetherflow_headless::scene_render_settings::Settings,events|{
        let mut sections=[false;7];sections[2]=true;let mut samples=1;
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,1800.))),events,..Default::default()},|root|{
            egui::CentralPanel::default().show(root,|ui|{render_engine_properties_draft(ui,&mut samples,settings,&mut sections);});
        });out.textures_delta.clear();
    };
    draw(&mut settings,vec![]);draw(&mut settings,vec![]);assert_eq!(settings,before);
    draw(&mut settings,vec![]);draw(&mut settings,vec![]);
    let expert=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("expert-lighting-header"))).unwrap().center();
    let click_expert=|pressed|egui::Event::PointerButton{pos:expert,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
    draw(&mut settings,vec![egui::Event::PointerMoved(expert),click_expert(true)]);
    draw(&mut settings,vec![click_expert(false)]);
    for _ in 0..12 {draw(&mut settings,vec![]);}
    for label in ["Final","Preview"]{
        let p=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("mapped-secondary-control",label)))).unwrap().center();
        let click=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(&mut settings,vec![egui::Event::PointerMoved(p),click(true)]);draw(&mut settings,vec![click(false)]);
        assert!(settings.final_render.mapped_secondary);assert_eq!(settings.preview.mapped_secondary,label=="Preview");
    }
}

#[cfg(test)]
mod native_item_orbit_regressions {
    use super::*;
    fn bytes(display:&aetherflow_headless::gpu_display::GpuDisplayTexture)->Vec<u8>{
        use eframe::wgpu::*;
        let ctx=aetherflow_headless::gpu_context::shared().unwrap();let stride=(display.width()*4).div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT)*COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer=ctx.device.create_buffer(&BufferDescriptor{label:None,size:u64::from(stride)*u64::from(display.height()),usage:BufferUsages::COPY_DST|BufferUsages::MAP_READ,mapped_at_creation:false});
        let mut encoder=ctx.device.create_command_encoder(&Default::default());encoder.copy_texture_to_buffer(TexelCopyTextureInfo{texture:display.texture(),mip_level:0,origin:Origin3d::ZERO,aspect:TextureAspect::All},TexelCopyBufferInfo{buffer:&buffer,layout:TexelCopyBufferLayout{offset:0,bytes_per_row:Some(stride),rows_per_image:Some(display.height())}},Extent3d{width:display.width(),height:display.height(),depth_or_array_layers:1});
        let submit=ctx.queue.submit([encoder.finish()]);let(tx,rx)=mpsc::channel();buffer.slice(..).map_async(MapMode::Read,move|r|{let _=tx.send(r);});ctx.device.poll(PollType::Wait{submission_index:Some(submit),timeout:Some(Duration::from_secs(10))}).unwrap();rx.recv().unwrap().unwrap();let mapped=buffer.slice(..).get_mapped_range().unwrap();mapped.chunks_exact(stride as usize).flat_map(|row|row[..display.width()as usize*4].iter().copied()).collect()
    }
    #[test]
    #[ignore="requires native Metal display channel readback"]
    fn native_channel_solo_uses_straight_rgb_and_exact_alpha(){
        use aetherflow_headless::{gpu_display::{self,DisplayChannel::*},gpu_frame::GpuFrame,render::{Image,ImageRole}};
        let frame=GpuFrame::upload_image(&Image{role:ImageRole::Color,width:1,height:1,time:Time::new(0,1).unwrap().validated().unwrap(),pixels:vec![[0.125,0.03125,0.,0.5]]},32,true).unwrap();
        for (channel,expected) in [(Red,137u8),(Green,71),(Blue,0),(Alpha,128)]{
            let display=gpu_display::prepare_canvas_channel(&frame,1,1,channel,&||false).unwrap();let p=bytes(&display);
            assert!(p[..3].iter().all(|x|x.abs_diff(expected)<=1),"{channel:?}: {p:?}");assert_eq!(p[3],255);
        }
    }

    #[test]
    fn inspection_light_angle_control_is_independent_and_wraps(){
        let (doc,layer)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let source=doc.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.replace_project(doc.clone());studio.project_selection=source;
        studio.gpu_device_lost=Some("event-only test".into());
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(760.,500.));
        let draw=|s:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},
            |root|{egui::CentralPanel::default().show(root,|ui|s.item_viewer(ui,&ctx));});out.textures_delta.clear();};
        let before=studio.session.snapshot();
        draw(&mut studio,vec![]);draw(&mut studio,vec![]);
        let rect=ctx.data(|data|data.get_temp::<Rect>(egui::Id::new("item-inspection-light-angle-rect"))).unwrap();
        let p=rect.center();let prior=studio.alpha.item_orbit;
        let click=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        let q=p+egui::vec2(65.,0.);
        draw(&mut studio,vec![egui::Event::PointerMoved(p),click(p,true)]);
        draw(&mut studio,vec![egui::Event::PointerMoved(q)]);draw(&mut studio,vec![click(q,false)]);
        let next=studio.alpha.item_orbit;
        assert_ne!(next.light_angle,prior.light_angle);
        assert!((0. ..360.).contains(&next.light_angle));
        assert_eq!((prior.yaw,prior.pitch,prior.dolly),(next.yaw,next.pitch,next.dolly));
        assert_ne!(prior.key(),next.key());assert_ne!(prior.light_direction(),next.light_direction());
        // A wheel event over the angle field must rotate the light, not dolly the camera.
        draw(&mut studio,vec![egui::Event::PointerMoved(p),egui::Event::MouseWheel{
            unit:egui::MouseWheelUnit::Point,phase:egui::TouchPhase::Move,delta:egui::vec2(0.,80.),modifiers:Default::default()}]);
        for _ in 0..4 {draw(&mut studio,vec![]);}
        let previous_angle=studio.alpha.item_orbit.light_angle;
        assert_ne!(previous_angle,next.light_angle);
        assert_eq!(studio.alpha.item_orbit.dolly,next.dolly);
        studio.alpha.item_orbit.reset_camera();
        assert_eq!(studio.alpha.item_orbit.light_angle,previous_angle);
        let previous_direction=studio.alpha.item_orbit.light_direction();
        studio.alpha.item_orbit.yaw=180.;studio.alpha.item_orbit.pitch=-20.;
        assert_eq!(studio.alpha.item_orbit.light_direction(),previous_direction);
        assert_eq!(icons::wrapped_degrees(360.),0.);assert_eq!(icons::wrapped_degrees(370.),10.);
        assert_eq!(icons::wrapped_degrees(-20.),340.);
        assert_eq!(studio.session.revision(),before.revision);assert_eq!(studio.session.snapshot().document,before.document);
    }

    #[test]
    fn inspection_light_intensity_and_color_actual_object_toolbar_selection_and_cache(){
        let (doc,first)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let (doc,second)=aetherflow_headless::primitives::add(&doc,"sphere").unwrap();
        let source=|id:&str|doc.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.replace_project(doc.clone());studio.project_selection=source(&first);
        studio.gpu_device_lost=Some("event-only test".into());
        let ctx=egui::Context::default();ctx.all_styles_mut(|s|s.animation_time=0.);
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,700.));
        let draw=|s:&mut Studio,events|ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.item_viewer(ui,&ctx));});
        let rect=|label:&str|ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(label))).unwrap();
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        draw(&mut studio,vec![]);draw(&mut studio,vec![]);let before=studio.session.snapshot();let prior=studio.alpha.item_orbit;
        let p=rect("item-inspection-light-intensity-rect").center();let q=p+egui::vec2(35.,0.);
        draw(&mut studio,vec![egui::Event::PointerMoved(p),button(p,true)]);draw(&mut studio,vec![egui::Event::PointerMoved(q)]);draw(&mut studio,vec![button(q,false)]);
        assert_ne!(studio.alpha.item_orbit.light_intensity,prior.light_intensity);assert_ne!(studio.alpha.item_orbit.key(),prior.key());
        let intensity=studio.alpha.item_orbit.light_intensity;
        let p=rect("item-inspection-light-color-rect").center();
        draw(&mut studio,vec![egui::Event::PointerMoved(p),button(p,true)]);draw(&mut studio,vec![button(p,false)]);
        let out=draw(&mut studio,vec![]);
        // Egui's actual picker paints a square saturation/value mesh.
        fn picker_square(shape:&egui::Shape)->Option<Rect>{match shape{
            egui::Shape::Mesh(mesh) if mesh.vertices.len()>400=>{let mut r=Rect::NOTHING;for v in &mesh.vertices{r.extend_with(v.pos);} (r.width()>60.&&(r.width()-r.height()).abs()<1.).then_some(r)},
            egui::Shape::Vec(shapes)=>shapes.iter().find_map(picker_square),_=>None}}
        let swatch=out.shapes.iter().find_map(|s|picker_square(&s.shape)).expect("native light color picker popup");
        let p=swatch.min+swatch.size()*0.65;
        draw(&mut studio,vec![egui::Event::PointerMoved(p),button(p,true)]);draw(&mut studio,vec![button(p,false)]);
        let next=studio.alpha.item_orbit;assert_ne!(next.light_color,prior.light_color);assert_eq!(next.light_intensity,intensity);
        assert_eq!((next.yaw,next.pitch,next.dolly),(prior.yaw,prior.pitch,prior.dolly));
        studio.project_selection=source(&second);draw(&mut studio,vec![]);
        assert_eq!(studio.alpha.item_orbit.inspection_light(),next.inspection_light(),"inspection light persists across actual selected objects");
        studio.alpha.item_orbit.reset_camera();assert_eq!(studio.alpha.item_orbit.inspection_light(),next.inspection_light());
        let (scene,t)=item_mesh_scene(&doc,&source(&second),next).unwrap();
        assert_eq!(aetherflow_headless::lighting::light(&scene),next.inspection_light());
        let prepared=prepare_mesh_inspection(&doc,&doc.composition().id,&std::collections::BTreeSet::from([second]),t).unwrap();
        let (prepared_next,_)=prepared.scene(next).unwrap();assert_eq!(aetherflow_headless::lighting::light(&prepared_next),next.inspection_light());
        let mut layout=next;layout.shaded=false;let (scene,_)=prepared.scene(layout).unwrap();assert_eq!(aetherflow_headless::lighting::light(&scene),next.inspection_light());
        studio.alpha.item_orbit.reset_light();assert_eq!(studio.alpha.item_orbit.inspection_light(),prior.inspection_light());
        assert!(studio.session.current(&before));assert_eq!(studio.session.snapshot().document,before.document);
    }

    #[test]
    #[ignore="Actual native Metal inspection light intensity/tint, matching coverage and Layout parity; explicit GPU lease"]
    fn native_inspection_intensity_tint_changes_shaded_not_layout_or_authored_final(){
        use aetherflow_headless::{lighting,scene_lights};
        let (doc,id)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let (doc,_)=scene_lights::create(&doc,scene_lights::Kind::Point).unwrap();
        let source=doc.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();
        let before=doc.serialize().unwrap();let t=Time::new(0,1).unwrap();
        let preview=|d:&Document|render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap().pixels;
        let final_pixels=render::at_time_gpu_cancelable(&doc,t,&||false).unwrap().readback_image().unwrap().pixels;
        let base=ItemOrbit::default();let variants=[base,ItemOrbit{light_intensity:0.3,..base},ItemOrbit{light_color:[1.,0.2,0.1],..base}];
        let mut shaded=Vec::new();let mut layout=Vec::new();
        for orbit in variants{
            let (d,_)=item_mesh_scene(&doc,&source,orbit).unwrap();assert_eq!(lighting::light(&d),orbit.inspection_light());
            shaded.push(preview(&d));let(d,_)=item_mesh_scene(&doc,&source,ItemOrbit{shaded:false,..orbit}).unwrap();layout.push(preview(&d));
        }
        for pixels in &shaded[1..]{assert!(shaded[0].iter().zip(pixels).all(|(a,b)|a[3]==b[3]));assert!(shaded[0].iter().zip(pixels).filter(|(a,b)|a[..3]!=b[..3]).count()>100);}
        assert!(shaded[0].iter().zip(&shaded[1]).filter(|(a,b)|a[0]>b[0]).count()>100);
        assert_eq!(layout[0],layout[1]);assert_eq!(layout[0],layout[2]);
        assert_eq!(render::at_time_gpu_cancelable(&doc,t,&||false).unwrap().readback_image().unwrap().pixels,final_pixels);
        assert_eq!(doc.serialize().unwrap(),before);
    }

    #[test]
    #[ignore="requires native Metal: light angle, hidden authored-light context and Final parity"]
    fn independent_directional_light_changes_native_shading_with_authored_lights_hidden(){
        use aetherflow_headless::{lighting,scene_lights};
        let (doc,id)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let source=doc.composition().layers.iter().find(|l|l.id==id).unwrap().source.clone().unwrap();
        let (doc,authored_light)=scene_lights::create(&doc,scene_lights::Kind::Point).unwrap();
        let before=doc.serialize().unwrap();
        let (first,t)=item_mesh_scene(&doc,&source,ItemOrbit::default()).unwrap();
        let (next,_)=item_mesh_scene(&doc,&source,ItemOrbit{light_angle:70.,..Default::default()}).unwrap();
        let cam=|d:&Document|d.composition().layers.iter().find(|l|l.camera.is_some()&&l.visible).unwrap().object_transform.clone().unwrap();
        assert_eq!(cam(&first),cam(&next));
        assert_eq!(lighting::surface(&first,&id),lighting::surface(&next,&id));
        assert!(!first.composition().layers.iter().find(|l|l.id==authored_light).unwrap().visible);
        assert!(scene_lights::resolved(&first,t).unwrap().is_empty());
        assert_ne!(lighting::light(&first).direction,lighting::light(&next).direction);
        let preview=|d:&Document|render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap().pixels;
        let a=preview(&first);let b=preview(&next);
        assert!(a.iter().zip(&b).filter(|(x,y)|x[..3]!=y[..3]).count()>100);
        assert!(a.iter().zip(&b).all(|(x,y)|x[3]==y[3]));
        let final_render=|d:&Document|render::at_time_gpu_cancelable(d,t,&||false).unwrap().readback_image().unwrap().pixels;
        assert_eq!(final_render(&first),final_render(&next),"transient inspection exception must not reach Final");
        assert_eq!(doc.serialize().unwrap(),before);
    }

    #[test]
    fn uninstanced_native_mesh_orbit_is_independent_and_resettable(){
        let (mut doc,layer)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let source=doc.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
        doc.composition_mut().layers.retain(|l|l.id!=layer);doc.composition_mut().layer_order.retain(|l|l!=&layer);
        aetherflow_headless::lighting::prune(&mut doc);
        let before=serde_json::to_vec(&doc).unwrap();
        let (first,_)=item_mesh_scene(&doc,&source,ItemOrbit::default()).unwrap();
        let (next,_)=item_mesh_scene(&doc,&source,ItemOrbit{yaw:145.,dolly:0.8,..Default::default()}).unwrap();
        let cam=|d:&Document|d.composition().layers.iter().find(|l|l.camera.is_some()).unwrap().object_transform.clone().unwrap();
        assert_ne!(cam(&first),cam(&next));assert_eq!(cam(&first),cam(&item_mesh_scene(&doc,&source,Default::default()).unwrap().0));
        assert_eq!(serde_json::to_vec(&doc).unwrap(),before);assert!(first.composition().layers.iter().any(|l|l.source.as_deref()==Some(source.as_str())&&l.spatial_coordinates));
    }
    #[test]
    fn real_item_viewer_pointer_orbit_keeps_document_revision(){
        let (doc,layer)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let source=doc.composition().layers.iter().find(|l|l.id==layer).unwrap().source.clone().unwrap();
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());studio.replace_project(doc.clone());studio.project_selection=source;
        // Exercise the actual UI and event routing without spawning unrelated
        // native worker jobs. The GPU test below independently renders both poses.
        studio.gpu_device_lost=Some("event-only test".into());
        let ctx=egui::Context::default();let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(700.,500.));
        let mut draw=|s:&mut Studio,events|{let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.item_viewer(ui,&ctx));});out.textures_delta.clear();};
        let revision=studio.session.revision();let loaded=studio.session.snapshot().document;draw(&mut studio,vec![]);let prior=studio.alpha.item_orbit;
        let p=egui::pos2(260.,160.);let q=p+egui::vec2(90.,30.);let click=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        draw(&mut studio,vec![egui::Event::PointerMoved(p),click(p,true)]);draw(&mut studio,vec![egui::Event::PointerMoved(q)]);draw(&mut studio,vec![click(q,false)]);
        assert_ne!(studio.alpha.item_orbit.key(),prior.key());assert!(studio.alpha.item_orbit.drag.is_none());
        assert_eq!(studio.session.revision(),revision);assert_eq!(studio.session.snapshot().document,loaded);
    }
    #[test]
    #[ignore="native Metal, actual native cubes and depth-tested wireframe"]
    fn wireframe_hidden_rear_mesh_does_not_show_edges(){
        let (doc,front)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();let(mut doc,rear)=aetherflow_headless::primitives::add(&doc,"cube").unwrap();
        editor::feature(&mut doc,"render-engine-properties.v1");let c=doc.composition_mut();c.width=256;c.height=256;c.render_engine.preview.direct_shadows=false;c.render_engine.preview.geometry_ao=false;c.render_engine.preview.scene_reflections=false;c.render_engine.preview.diffuse_bounce=false;
        for (id,z,scale) in [(front.as_str(),0.,1.1),(rear.as_str(),-260.,0.45)]{let l=c.layers.iter_mut().find(|l|l.id==id).unwrap();let t=l.object_transform.as_mut().unwrap();t.position=[128.,128.,z];t.scale=[scale;3];t.rotation=[0.;3];}
        let t=Time::new(0,1).unwrap();aetherflow_headless::scene_render_settings::request_wireframe_viewport(&mut doc,0.8);
        let render=|d:&Document|render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap().pixels;
        let hidden=render(&doc);doc.composition_mut().layers.iter_mut().find(|l|l.id==rear).unwrap().visible=false;assert_eq!(hidden,render(&doc));
        let mut orbit=ItemOrbit{wireframe:true,shaded:false,yaw:120.,..Default::default()};orbit.reset_camera();assert!(orbit.wireframe&&!orbit.shaded);assert_eq!(orbit.yaw,ItemOrbit::default().yaw);
    }
    #[test]
    #[ignore="requires actual portable artist project and native Metal, wireframe overlay/equality evidence"]
    fn wireframe_overlay_actual_relief_and_pure_export(){
        let _effects=enable_review47_stone_effects_for_tests();let path=std::env::var("AFS_REVIEW47_STONE_FIXTURE").unwrap();let doc=aetherflow_headless::storage::open(std::path::Path::new(&path)).unwrap();
        let before=doc.serialize().unwrap();let (plain,t)=item_mesh_scene(&doc,"h-stone-1-2-asset",Default::default()).unwrap();
        let (wire,_)=item_mesh_scene(&doc,"h-stone-1-2-asset",ItemOrbit{wireframe:true,..Default::default()}).unwrap();
        assert!(aetherflow_headless::scene_render_settings::wireframe_requested(&wire));assert!(!aetherflow_headless::scene_render_settings::wireframe_requested(&plain));
        let native=|d:&Document|render::at_time_gpu_preview_cancelable(d,t,1,&||false).unwrap().readback_image().unwrap();
        let p=native(&plain);let actual=aetherflow_headless::gpu_scene::last_scene_triangle_count();let w=native(&wire);let actual_wire=aetherflow_headless::gpu_scene::last_scene_triangle_count();
        assert!(actual>1000,"actual tessellated relief faces: {actual}");assert_eq!(actual,actual_wire);
        assert!(p.pixels.iter().zip(&w.pixels).filter(|(x,y)|x[..3]!=y[..3]).count()>100);assert!(p.pixels.iter().zip(&w.pixels).all(|(x,y)|x[3]==y[3]));
        let final_plain=render::at_time_gpu_cancelable(&plain,t,&||false).unwrap().readback_image().unwrap();let final_wire=render::at_time_gpu_cancelable(&wire,t,&||false).unwrap().readback_image().unwrap();assert_eq!(final_plain.pixels,final_wire.pixels,"no exported topology even if a transient marker is present");
        let (layout,_)=item_mesh_scene(&doc,"h-stone-1-2-asset",ItemOrbit{shaded:false,..Default::default()}).unwrap();let (layout_wire,_)=item_mesh_scene(&doc,"h-stone-1-2-asset",ItemOrbit{shaded:false,wireframe:true,..Default::default()}).unwrap();let l=native(&layout);let lw=native(&layout_wire);assert_ne!(l.pixels,lw.pixels);assert!(l.pixels.iter().zip(&lw.pixels).all(|(x,y)|x[3]==y[3]));
        if let Ok(out)=std::env::var("AFS_WIREFRAME_PROOFS"){for (name,img) in [("Shaded",p),("Shaded-Wire",w),("Layout",l),("Layout-Wire",lw)]{std::fs::write(std::path::Path::new(&out).join(format!("{name}.png")),render::png_bytes(&img).unwrap()).unwrap();}}
        assert_eq!(doc.serialize().unwrap(),before);
    }
    #[test]
    #[ignore="requires actual portable artist project and native Metal"]
    fn item_orbit_renders_actual_authored_graph_relief_without_changing_project(){
        let _effects=enable_review47_stone_effects_for_tests();
        let path=std::env::var("AFS_REVIEW47_STONE_FIXTURE").unwrap();let doc=aetherflow_headless::storage::open(std::path::Path::new(&path)).unwrap();
        let before=serde_json::to_vec(&doc).unwrap();let source="h-stone-1-2-asset";let a=doc.assets.iter().find(|a|a.id==source).unwrap().clone();
        let (preview,_)=item_mesh_scene(&doc,source,Default::default()).unwrap();let l=preview.composition().layers.iter().find(|l|l.source.as_deref()==Some(source)).unwrap();
        assert_eq!(l.material.as_deref(),Some("grainBalanced-h-stone-1-2"));assert!(aetherflow_headless::lighting::surface(&preview,&l.id).unwrap().maps.displacement>0.);
        let identity=item_source_identity_at(&doc,Some(&a),None,0,ITEM_DEFAULT_FPS);
        let mut pixels=vec![];
        for orbit in [ItemOrbit::default(),ItemOrbit{yaw:130.,dolly:0.9,..Default::default()},ItemOrbit{light_angle:75.,..Default::default()}]{
            let image=item_gpu_preview_at_orbit(doc.clone(),Some(a.clone()),None,0,ITEM_DEFAULT_FPS,&identity,Some(orbit),Default::default(),&||false).unwrap();
            assert_eq!((image.width(),image.height()),(512,512));
            let rgba=bytes(&image);assert!(rgba.chunks_exact(4).any(|p|p[3]>0));pixels.push(rgba);
        }
        assert_ne!(pixels[0],pixels[1],"actual native orbit must change camera pixels");
        let (lit,_)=item_mesh_scene(&doc,source,ItemOrbit{light_angle:75.,..Default::default()}).unwrap();
        let camera=|d:&Document|d.composition().layers.iter().find(|l|l.camera.is_some()&&l.visible).unwrap().object_transform.clone().unwrap();
        assert_eq!(camera(&preview),camera(&lit));
        assert!(pixels[0].chunks_exact(4).zip(pixels[2].chunks_exact(4))
            .filter(|(x,y)|x[..3]!=y[..3]).count()>100,"actual graph relief responds to independent world light");
        assert!(pixels[0].chunks_exact(4).zip(pixels[2].chunks_exact(4)).all(|(x,y)|x[3]==y[3]),"light angle does not change coverage");
        assert_eq!(serde_json::to_vec(&doc).unwrap(),before);
    }
}


#[test]
fn per_comp_engine_selector_native_pointer_preserves_inactive_authored_controls(){
    use aetherflow_headless::scene_render_settings::{Settings,Engine};
    let ctx=egui::Context::default();
    let mut settings=Settings::default();settings.final_render.diffuse_bounce=true;settings.final_render.lens.radius=12;
    settings.preview.geometry_ao=true;let baseline=settings;
    let draw=|settings:&mut Settings,events|{
        let mut sections=[true;7];let mut samples=4;
        let _=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,2800.))),events,..Default::default()},|root|{
            egui::CentralPanel::default().show(root,|ui|{render_engine_properties_draft(ui,&mut samples,settings,&mut sections);});
        });
    };
    let click=|settings:&mut Settings,pos:egui::Pos2|{
        let event=|pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(settings,vec![egui::Event::PointerMoved(pos),event(true)]);
        draw(settings,vec![event(false)]);
    };
    for engine in [Engine::FastRaster,Engine::Advanced3d]{
        draw(&mut settings,vec![]);draw(&mut settings,vec![]);
        let menu=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("composition-render-engine-select"))).unwrap().center();
        click(&mut settings,menu);draw(&mut settings,vec![]);
        let option=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("composition-render-engine-option",engine.label())))).unwrap().center();
        click(&mut settings,option);draw(&mut settings,vec![]);
        assert_eq!(settings.engine,engine);assert_eq!(settings.preview,baseline.preview);assert_eq!(settings.final_render,baseline.final_render);
    }
    assert_eq!(settings,baseline);
}


#[test]
fn artist_lighting_controls_hide_diagnostics_without_mutating_legacy_optins(){
    use aetherflow_headless::scene_render_settings::Settings;
    let ctx=egui::Context::default();let mut settings=Settings::default();
    settings.preview.bounded_scene_dispatch=true;settings.preview.wavefront_diffuse_gi=true;
    settings.preview.wavefront_banded_residency=true;settings.final_render.local_opaque_shadow_acceleration=true;
    let original=settings;let mut sections=[true;7];let mut samples=4;
    let out=ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,3500.))),..Default::default()},|root|{
        egui::CentralPanel::default().show(root,|ui|{render_engine_properties_draft(ui,&mut samples,&mut settings,&mut sections);});
    });
    fn contains(s:&egui::Shape,t:&str)->bool{match s{egui::Shape::Text(v)=>v.galley.text().contains(t),egui::Shape::Vec(v)=>v.iter().any(|s|contains(s,t)),_=>false}}
    let has=|t:&str|out.shapes.iter().any(|s|contains(&s.shape,t));
    assert!(has("Developer renderer diagnostics"));assert!(has("Direct surface lights"));assert!(has("Diffuse GI"));
    assert!(has("GI sampling quality"));assert!(has("Expert lighting settings"));
    for hidden in ["Bounded GPU scene dispatch","Wavefront diffuse GI","Banded GI memory","Local opaque shadow acceleration","Directional diffuse transport","Diffuse GI reconstruction","Mapped secondary materials + text shadows","bounce depth","independent GI paths","transport samples"]{assert!(!has(hidden),"unexpected diagnostic control {hidden}");}
    assert_eq!(original,settings);assert_eq!(samples,4);
}

#[test]
fn artist_gi_quality_native_composition_card_pointer_preserves_custom_undo_and_reopen(){
    use aetherflow_headless::scene_render_settings as rs;
    use super::properties_layout::{RenderSettingsView,RenderSettingsTab};
    // Real document owner and exact persisted preexisting custom settings.
    let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
    let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
    let mut doc=editor::blank();
    let id=doc.composition().id.clone();
    let mut authored=rs::Settings::default();
    authored.preview.diffuse_bounce=true;
    authored.preview.diffuse_path_samples=2;
    authored.preview.diffuse_bounce_depth=2;
    authored.preview.transport_samples=9;
    authored.preview.directional_diffuse_transport=true;
    authored.preview.mapped_secondary=true;
    authored.final_render.diffuse_path_samples=64;
    authored.final_render.diffuse_bounce_depth=3;
    authored.final_render.transport_samples=16;
    authored.final_render.diffuse_gi_denoise=true;
    authored.final_render.bounded_scene_dispatch=true;
    authored.final_render.wavefront_diffuse_gi=true;
    doc.composition_mut().render_engine=authored;
    for f in ["render-engine-properties.v1",rs::DIFFUSE_PATH_SAMPLES_FEATURE,rs::DIRECTIONAL_DIFFUSE_FEATURE,rs::MAPPED_SECONDARY_FEATURE,rs::DIFFUSE_GI_DENOISE_FEATURE,rs::BOUNDED_SCENE_DISPATCH_FEATURE,rs::WAVEFRONT_DIFFUSE_GI_FEATURE]{editor::feature(&mut doc,f);}
    doc.validate().unwrap();
    studio.session=Session::new(doc).unwrap();studio.session.saved(&studio.session.snapshot());
    studio.project_selection=id;studio.ux.inspector_project=true;
    studio.ux.prefs.composition_render_settings=RenderSettingsView{open:true,tab:RenderSettingsTab::Engine};
    let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
    let draw=|s:&mut Studio,events|{
        ctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(340.,1800.))),events,..Default::default()},|ui|{
            egui::CentralPanel::default().show(ui,|ui|assert!(s.project_comp_properties(ui)));
        })
    };
    let tap=|s:&mut Studio,pos:egui::Pos2|{
        for pressed in [true,false]{draw(s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
        draw(s,vec![])
    };
    let at=|key:egui::Id|ctx.data(|d|d.get_temp::<egui::Rect>(key)).unwrap().center();
    let before=studio.session.snapshot();
    draw(&mut studio,vec![]);let out=draw(&mut studio,vec![]);
    assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Custom")));
    assert!(studio.session.current(&before));
    assert_eq!(studio.session.snapshot().document.serialize().unwrap(),before.document.serialize().unwrap());
    assert_eq!(rs::effective(studio.session.document()),authored.final_render);
    // Select a real supported quality budget. No unrelated field changes.
    tap(&mut studio,at(egui::Id::new("artist-gi-quality-select")));
    tap(&mut studio,at(egui::Id::new(("artist-gi-quality-option","High"))));
    let mut expected=authored;expected.preview.diffuse_path_samples=16;expected.final_render.diffuse_path_samples=64;
    let after=studio.session.snapshot();
    assert_eq!(after.document.composition().render_engine,expected);
    assert_eq!(after.revision,before.revision+1);
    assert_eq!(Document::parse(&after.document.serialize().unwrap()).unwrap(),after.document);
    // Independent Final enable uses the saved path budget, does not set
    // another preset or mutate Preview/other lighting options.
    tap(&mut studio,at(egui::Id::new(("artist-gi-enable","Final"))));
    expected.final_render.diffuse_bounce=true;
    let enabled=studio.session.snapshot();
    assert_eq!(enabled.document.composition().render_engine,expected);
    assert_eq!(rs::effective(&enabled.document),expected.final_render);
    assert_eq!(Document::parse(&enabled.document.serialize().unwrap()).unwrap(),enabled.document);
    studio.session.undo(studio.session.revision()).unwrap();assert_eq!(studio.session.snapshot().document,after.document);
    studio.session.undo(studio.session.revision()).unwrap();assert_eq!(studio.session.snapshot().document,before.document);
    draw(&mut studio,vec![]);
    // Expert inspection never changes saved custom settings.
    tap(&mut studio,at(egui::Id::new("expert-lighting-header")));
    assert_eq!(studio.session.snapshot().document,before.document);
}
