use super::*;
use std::collections::HashMap;
type WorldCage=Arc<aetherflow_headless::scene3d::SelectionGeometry>;
#[derive(Default)]
struct PaintCages{cages:HashMap<String,Option<WorldCage>>,coordinates:usize}
fn cage_cost(cage:&WorldCage)->usize{
    cage.0.len().saturating_mul(3).saturating_add(cage.1.len().saturating_mul(2))
}

// Exact authored identity only; not a render/material cache. Retain no
// document itself and bound retained coordinates. Complex graph/recipe
// cages are memoized only inside one immutable paint borrow.
#[derive(Default)]
struct AuthoredCages {
    document:std::sync::Weak<Document>,
    time:Option<Time>,
    cages:HashMap<String,WorldCage>,
    coordinates:usize,
}
impl AuthoredCages{
    fn reset_for(&mut self,doc:Option<&Arc<Document>>,time:Time){
        if let Some(doc)=doc{
            let weak=Arc::downgrade(doc);
            if !self.document.ptr_eq(&weak)||self.time!=Some(time){
                self.cages.clear();self.coordinates=0;self.document=weak;self.time=Some(time);
            }
        }else{*self=Self::default();}
    }
    fn persistent(doc:&Document,l:&Layer)->bool{
        l.modifiers.is_empty()&&!aetherflow_headless::mograph3d::generator(l)
            &&!aetherflow_headless::rigging::owns(doc,&l.id)
            &&!aetherflow_headless::mograph_spatial_publication::member(doc,&l.id)
            &&l.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id))
                .is_none_or(|a|aetherflow_headless::geometry::recipe(a).is_none())
    }
    fn authored(&mut self,local:&mut PaintCages,doc:&Document,l:&Layer,time:Time)->Option<WorldCage>{
        if let Some(cage)=local.cages.get(&l.id){return cage.clone();}
        if let Some(cage)=self.cages.get(&l.id){return Some(cage.clone());}
        aetherflow_headless::profile_capture::count("Studio / Four Views evaluated cage",1);
        let value=aetherflow_headless::scene3d::selection_geometry(doc,l,time).ok().map(Arc::new);
        if let Some(cage)=value.as_ref(){
            let cost=cage_cost(cage);
            if self.time==Some(time)&&Self::persistent(doc,l)&&self.cages.len()<4096&&self.coordinates.saturating_add(cost)<=300_000{
                self.coordinates+=cost;self.cages.insert(l.id.clone(),cage.clone());
            }
        }
        let cost=value.as_ref().map_or(0,cage_cost);
        if local.cages.len()<4096&&local.coordinates.saturating_add(cost)<=300_000{
            local.coordinates+=cost;local.cages.insert(l.id.clone(),value.clone());
        }
        value
    }
}
#[derive(Default)]
pub struct State {
    pub enabled: bool,
    pub full_view: Option<usize>,
    /// Real last-painted viewport rectangles; no guessing from panel or
    /// previously focused quadrant. Retain the last camera extent when
    /// only an orthographic view is being displayed.
    quadrants:[Option<(Rect,egui::LayerId)>;4],
    camera_points:Option<[f32;2]>,
    tilde_return_to_dock:bool,
    pub editor: editor_camera_ui::State,
    pub navigation: [view_navigation::Navigation; 4],
    pub focus: usize,
    pub rotate: bool,
    drag: Option<Drag>,
    authored_cages:AuthoredCages,
}
impl State{
    pub(super) fn transform_drag_active(&self)->bool{self.drag.is_some()}
    pub(super) fn reset_tilde_layout(&mut self){self.full_view=None;self.tilde_return_to_dock=false;}
    pub(super) fn camera_points(&self)->Option<[f32;2]>{self.camera_points}
    pub(super) fn hover_quadrant(&self,ctx:&egui::Context)->Option<usize>{
        let p=ctx.pointer_hover_pos()?;let layer=ctx.layer_id_at(p)?;
        self.quadrants.iter().position(|r|r.is_some_and(|(r,l)|l==layer&&r.contains(p)))
    }
    /// Called only in maximized Composition. The fourth key always backs
    /// out to the main dock; it never accidentally solos a quadrant.
    pub(super) fn tilde_nested(&mut self,ctx:&egui::Context)->bool{
        if self.full_view.is_some(){self.full_view=None;self.tilde_return_to_dock=true;return true;}
        if self.tilde_return_to_dock{self.tilde_return_to_dock=false;return false;}
        let Some(view)=self.hover_quadrant(ctx)else{return false;};
        self.full_view=Some(view);self.focus=view;true
    }
}
struct Drag {
    layer: Layer,
    view: usize,
    start: egui::Pos2,
    current: egui::Pos2,
    scale: f32,
    rotate: bool,
    axis: Option<usize>,
    mesh: bool,
    session: u64,
    revision: u64,
}
/// Evaluated world bounds, not raw source size. Volumes resolve their
/// actual oriented Density domain; selected nulls may be a single pivot.
fn frame_points(doc:&Document,selected:&std::collections::BTreeSet<String>,time:Time)->Vec<[f64;3]>{
    let mut out=Vec::new();
    for layer in doc.composition().layers.iter().filter(|l|selected.contains(&l.id)&&evaluate::layer_enabled_in_scope(doc,l,time)){
        if let Some(owner)=aetherflow_headless::volume_graph::owner_for_layer(doc,&doc.composition().id,&layer.id){
            if let(Ok(world),Some(effect))=(aetherflow_headless::volume_graph::world_transform(doc,&owner,time),layer.effects.iter().find(|e|e.enabled&&e.kind=="density3d")){
                out.extend(world.corners(doc,&aetherflow_headless::effects::animated(effect,time)));
            }
        }else if layer.scene_3d&&layer.camera.is_none(){
            if let Ok((vertices,_,pivot))=aetherflow_headless::scene3d::selection_geometry(doc,layer,time){if vertices.is_empty(){out.push(pivot);}else{out.extend(vertices);}}
        }
    }
    out
}
fn fit_points(points:impl Iterator<Item=[f64;2]>,reference:[f64;2],area:Rect,base_scale:f32)->Option<(f32,Vec2)>{
    let mut low=[f64::INFINITY;2];let mut high=[f64::NEG_INFINITY;2];
    for p in points.filter(|p|p.iter().all(|v|v.is_finite())){for i in 0..2{low[i]=low[i].min(p[i]);high[i]=high[i].max(p[i]);}}
    if !low[0].is_finite()||!base_scale.is_finite()||base_scale<=0.{return None;}
    let span=[(high[0]-low[0]).max(20.) as f32,(high[1]-low[1]).max(20.) as f32];
    let zoom=(0.78*(area.width()/span[0]).min(area.height()/span[1])/base_scale).clamp(0.1,8.);
    let center=[(low[0]+high[0])*0.5,(low[1]+high[1])*0.5];
    let pan=egui::vec2((reference[0]-center[0])as f32,(reference[1]-center[1])as f32)*base_scale*zoom;
    Some((zoom,pan))
}
fn axes(view: usize) -> (usize, usize, usize) {
    match view {
        1 => (0, 1, 2),
        2 => (2, 1, 0),
        _ => (0, 2, 1),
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
/// Screen-space light markers are editor chrome only. Their world pivot
/// remains the authored light transform used by scene3d and the gizmos.
#[derive(Debug, Clone)]
pub(super) struct LightMarker {
    cone: Vec<[egui::Pos2; 2]>,
    origin: egui::Pos2,
    kind: aetherflow_headless::scene_lights::Kind,
    direction: Option<egui::Vec2>,
    pub(super) bounds: Rect,
}
pub(super) fn light_marker_in_document(doc:&Document,layer:&Layer,time:Time,project:impl Fn([f64;3])->Option<egui::Pos2>)->Option<LightMarker>{
    if !aetherflow_headless::rigging::owns(doc,&layer.id)&&!doc.required_features.iter().any(|f|f==aetherflow_headless::light_graph::FEATURE){
        return light_marker(layer,time,project);
    }
    let pose=aetherflow_headless::light_graph::world_pose(doc,layer,time).ok()??;
    let mut display=layer.clone();display.object_transform=Some(pose);
    display.tracks.retain(|t|aetherflow_headless::document::object_property(&t.property).is_none());
    display.animation_nodes.clear();
    light_marker(&display,time,project)
}
pub(super) fn light_marker(
    layer:&Layer,time:Time,project:impl Fn([f64;3])->Option<egui::Pos2>
)->Option<LightMarker>{
    use aetherflow_headless::scene_lights::Kind;
    let kind=layer.light.as_ref()?.kind;
    let transform=evaluate::object_transform(layer,time).ok()??;
    let origin=project(transform.position)?;
    if !origin.x.is_finite() || !origin.y.is_finite(){return None;}
    let direction=if kind==Kind::Directional {
        // scene_lights::resolved rotates +Z as surface-to-light. The icon
        // points along emitted light, therefore the opposite (local -Z).
        let vector=rotate([0.,0.,-36.],transform.rotation);
        let endpoint=|sign:f64|project(std::array::from_fn(|i|transform.position[i]+sign*vector[i]));
        endpoint(1.).map(|p|p-origin).or_else(||endpoint(-1.).map(|p|origin-p))
            .filter(|d|d.x.is_finite()&&d.y.is_finite()&&d.length_sq()>0.0025)
            .map(|d|d.normalized())
    }else{None};
    let mut bounds=Rect::from_center_size(origin,egui::Vec2::splat(30.));
    if let Some(direction)=direction{
        bounds=bounds.union(Rect::from_center_size(origin+direction*25.,egui::Vec2::splat(16.)));
    }
    // Pick only the pivot. A wide cone must not steal object drags.
    let mut cone = Vec::new();
    if kind==Kind::Area {
        let w=evaluate::value(layer,"lightAreaWidth",time).ok()?.as_f64()?*0.5;
        let shape=layer.light.as_ref()?.area_shape;
        let h=if shape.is_rectangle(){evaluate::value(layer,"lightAreaHeight",time).ok()?.as_f64()?*0.5}else{w};
        let projected=|local|{
            let d=rotate(local,transform.rotation);
            project(std::array::from_fn(|i|transform.position[i]+d[i])).filter(|p|p.x.is_finite()&&p.y.is_finite())
        };
        if shape==aetherflow_headless::scene_lights::AreaShape::Disk{
            let mut previous=None;
            for i in 0..=48{
                let angle=std::f64::consts::TAU*i as f64/48.;
                let current=projected([w*angle.cos(),h*angle.sin(),0.]);
                if let (Some(a),Some(b))=(previous,current){cone.push([a,b]);}
                previous=current;
            }
        }else{
            let corners=[[-w,-h,0.],[w,-h,0.],[w,h,0.],[-w,h,0.]].map(projected);
            for i in 0..4 {
                if let (Some(a),Some(b))=(corners[i],corners[(i+1)%4]) {cone.push([a,b]);}
            }
        }
        if let Some(end)=projected([0.,0.,-60.]) {cone.push([origin,end]);}
    }
    if kind == Kind::Spot {
        let sample = |name: &str| evaluate::value(layer, name, time).ok()?.as_f64();
        let half = sample("lightConeAngle")?.to_radians() * 0.5;
        let feather = sample("lightConeFeather")? / 100.;
        let depth = sample("lightDistance")?.min(300.) * half.cos();
        let projected = |local| {
            let d = rotate(local, transform.rotation);
            project(std::array::from_fn(|i| transform.position[i] + d[i]))
                .filter(|p| p.x.is_finite() && p.y.is_finite())
        };
        for (k, angle) in [half, half * (1. - feather)].into_iter().enumerate() {
            if k == 1 && (feather == 0. || angle == 0.) { continue; }
            let radius = depth * angle.tan();
            let mut last = None;
            for i in 0..=32 {
                let a = std::f64::consts::TAU * i as f64 / 32.;
                let next = projected([radius * a.cos(), radius * a.sin(), -depth]);
                if let Some(q) = next {
                    if let Some(prev) = last { cone.push([prev,q]); }
                    if k == 0 && i < 32 && i % 8 == 0 { cone.push([origin,q]); }
                }
                last = next;
            }
        }
        // Actual angular shutters intersect the cone's projected cross section.
        // Draw their clipped chords, including inward feather boundaries;
        // the pivot-only pick rectangle stays untouched.
        if layer.light.as_ref().is_some_and(|s|s.barn_doors.enabled){
            let cuts=["lightBarnDoorLeft","lightBarnDoorRight","lightBarnDoorTop","lightBarnDoorBottom"]
                .map(|name|sample(name).unwrap_or(0.));
            let soft=sample("lightBarnDoorFeather").unwrap_or(0.).to_radians();
            let radius=depth*half.tan();
            let outer=cuts.map(|c|depth*(half*(1.-c/100.)).tan());
            let inside=cuts.map(|c|depth*(half*(1.-c/100.)-soft).tan());
            let limits=[-outer[0],outer[1],-outer[2],outer[3]];
            for i in 0..4{
                if cuts[i]<=0.{continue;}
                for (n,at) in [outer[i],inside[i]].into_iter().enumerate(){
                    if n==1&&soft==0.{continue;}
                    let sign=if i%2==0{-1.}else{1.};let at=sign*at;
                    if at.abs()>radius{continue;}
                    let span=(radius*radius-at*at).max(0.).sqrt();
                    let axis=if i<2{2}else{0};let lo=(-span).max(limits[axis]);let hi=span.min(limits[axis+1]);
                    if lo>=hi{continue;}
                    let local=|q|if i<2{[at,q,-depth]}else{[q,at,-depth]};
                    if let (Some(a),Some(b))=(projected(local(lo)),projected(local(hi))){cone.push([a,b]);}
                }
            }
        }
    }
    Some(LightMarker{origin,kind,direction,bounds,cone})
}
impl LightMarker{
    /// Composition picking follows the painted screen-space strokes rather
    /// than the large world-space pivot AABB. Do not capture the empty
    /// interior of a wide emitter/cone or distant ordinary artwork.
    pub(super) fn hit_distance(&self,point:egui::Pos2)->Option<f32>{
        use aetherflow_headless::scene_lights::Kind;
        if !point.x.is_finite()||!point.y.is_finite(){return None;}
        let p=self.origin;
        let radial=point.distance(p);
        let mut distance=if radial<=8.{radial}else{f32::INFINITY};
        let mut line=|a:egui::Pos2,b:egui::Pos2|{
            let edge=b-a;let len=edge.length_sq();
            let t=if len>0.{((point-a).dot(edge)/len).clamp(0.,1.)}else{0.};
            distance=distance.min(point.distance(a+edge*t));
        };
        match self.kind{
            Kind::Spot|Kind::Area=>for &[a,b] in &self.cone{line(a,b);},
            Kind::Point=>{
                for i in 0..8{
                    let angle=i as f32*std::f32::consts::TAU/8.;
                    let d=egui::vec2(angle.cos(),angle.sin());
                    line(p+d*8.,p+d*12.);
                }
            }
            Kind::Directional=>{
                let v=[p+egui::vec2(0.,-8.),p+egui::vec2(8.,0.),p+egui::vec2(0.,8.),p+egui::vec2(-8.,0.)];
                for i in 0..4{line(v[i],v[(i+1)%4]);}
                if let Some(d)=self.direction{
                    let tip=p+d*25.;let n=egui::vec2(-d.y,d.x);
                    line(p+d*9.,tip);line(tip,tip-d*8.+n*5.);line(tip,tip-d*8.-n*5.);
                }
            }
            Kind::Ambient=>distance=distance.min((radial-10.).abs()),
        }
        // 5px outside ink plus the central pivot target, fixed in screen
        // points at any comp zoom or adaptive render resolution.
        if radial<=8. || distance<=5.{Some(distance)}else{None}
    }
    pub(super) fn paint(&self,painter:&egui::Painter,selected:bool){
        use aetherflow_headless::scene_lights::Kind;
        let p=self.origin;
        let tint=if selected{Color32::LIGHT_BLUE}else{Color32::from_rgb(235,195,111)};
        let ink=egui::Stroke::new(if selected{2.}else{1.35},tint);
        // Dark outline preserves legibility against bright footage.
        let halo=egui::Stroke::new(ink.width+2.,Color32::from_black_alpha(190));
        let line=|a:egui::Pos2,b:egui::Pos2|{
            painter.line_segment([a,b],halo);
            painter.line_segment([a,b],ink);
        };
        match self.kind{
            Kind::Ambient=>{
                for radius in [4.,10.]{
                    painter.circle_stroke(p,radius,halo);
                    painter.circle_stroke(p,radius,ink);
                }
            }
            Kind::Spot|Kind::Area=>{
                for &[a,b] in &self.cone { line(a,b); }
                painter.circle_stroke(p,4.,halo);
                painter.circle_stroke(p,4.,ink);
            }
            Kind::Point=>{
                painter.circle_stroke(p,5.5,halo);
                painter.circle_stroke(p,5.5,ink);
                for i in 0..8 {
                    let a=i as f32*std::f32::consts::TAU/8.;
                    let d=egui::vec2(a.cos(),a.sin());
                    line(p+d*8.,p+d*12.);
                }
            }
            Kind::Directional=>{
                // Diamond source; arrow follows projected emission. A
                // diamond with center dot is the end-on view of the source,
                // not an arbitrary direction for a foreshortened arrow.
                let vertices=[p+egui::vec2(0.,-8.),p+egui::vec2(8.,0.),
                    p+egui::vec2(0.,8.),p+egui::vec2(-8.,0.)];
                for i in 0..4{line(vertices[i],vertices[(i+1)%4]);}
                if let Some(d)=self.direction{
                    let tip=p+d*25.;
                    let n=egui::vec2(-d.y,d.x);
                    line(p+d*9.,tip);
                    line(tip,tip-d*8.+n*5.);
                    line(tip,tip-d*8.-n*5.);
                }else{
                    painter.circle_filled(p,2.6,Color32::from_black_alpha(190));
                    painter.circle_filled(p,1.6,tint);
                }
            }
        }
    }
}

fn candidate(d: &Drag, time: Time) -> aetherflow_headless::document::ObjectTransform {
    let mut object = evaluate::object_transform(&d.layer, time).unwrap().unwrap();
    let delta = d.current - d.start;
    let (a, b, normal) = axes(d.view);
    if d.rotate {
        object.rotation[normal] += delta.x as f64 * 0.5;
    } else {
        let mut offset = [0.; 3];
        if d.axis.is_none_or(|x| x == a) {
            offset[a] = delta.x as f64 / d.scale as f64;
        }
        if d.axis.is_none_or(|x| x == b) {
            offset[b] = delta.y as f64 / d.scale as f64;
        }
        if !d.layer.spatial_coordinates && d.layer.camera.is_none() {
            let tr = evaluate::transform(&d.layer, time).unwrap();
            let (s, c) = tr.rotation.to_radians().sin_cos();
            let x = (offset[0] * c + offset[1] * s) / tr.scale[0];
            offset[1] = (-offset[0] * s + offset[1] * c) / tr.scale[1];
            offset[0] = x;
            if d.mesh {
                let unit = d.layer.size[0].min(d.layer.size[1]) * 0.32;
                offset[0] /= unit;
                offset[1] /= -unit;
                offset[2] /= unit * (tr.scale[0] * tr.scale[1]).sqrt();
            }
        }
        for (p, v) in object.position.iter_mut().zip(offset) {
            *p += v;
        }
    }
    object
}
impl Studio {
    /// Frame inspection only. The authored render camera and all other
    /// quadrants are untouched. No selected geometry -> ordinary Fit reset.
    fn frame_selected_quadrant(&mut self,doc:&Document,view:usize,content:Rect,focal:f64){
        if view==0&&self.authoring.views.editor.enabled{self.frame_editor_camera(!self.selected_ids().is_empty());return;}
        let c=doc.composition();let points=frame_points(doc,&self.selected_ids(),self.time());
        let fit=if view==0{
            let scale=(content.width()/c.width as f32).min(content.height()/c.height as f32);
            fit_points(points.into_iter().filter_map(|p|aetherflow_headless::scene3d::project_point(doc,p,self.time()).ok().flatten()),
                [c.width as f64*0.5,c.height as f64*0.5],content,scale)
        }else{
            let(a,b,_)=axes(view);let center=[c.width as f64*0.5,c.height as f64*0.5,focal*0.5];
            let scale=(content.width()/((c.width.max(c.height)as f64+focal)*1.25)as f32)
                .min(content.height()/((c.width.max(c.height)as f64+focal)*1.25)as f32);
            fit_points(points.into_iter().map(|p|[p[a],p[b]]),[center[a],center[b]],content,scale)
        };
        if let Some((zoom,pan))=fit{self.authoring.views.navigation[view].zoom=zoom;self.authoring.views.navigation[view].pan=pan;}
        else{self.authoring.views.navigation[view]=Default::default();}
    }
    pub(super) fn frame_selected_single_camera(&mut self,doc:&Document,content:Rect){
        let c=doc.composition();let points=frame_points(doc,&self.selected_ids(),self.time());
        let scale=(content.width()/c.width as f32).min(content.height()/c.height as f32).min(1.5);
        if let Some((zoom,pan))=fit_points(points.into_iter().filter_map(|p|aetherflow_headless::scene3d::project_point(doc,p,self.time()).ok().flatten()),
            [c.width as f64*0.5,c.height as f64*0.5],content,scale){self.zoom=zoom;self.alpha.pan=pan;}
        else{self.zoom=1.;self.alpha.pan=Vec2::ZERO;}
    }
    pub(super) fn four_view_tools(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        if self.layer().is_some_and(|l| l.camera.is_some()) {
            for (rotate, icon, label) in [
                (false, icons::Icon::Select, "Move camera"),
                (true, icons::Icon::Rotate, "Rotate camera"),
            ] {
                if icons::button(ui, icon, self.authoring.views.rotate == rotate, label).clicked() {
                    self.authoring.views.rotate = rotate;
                }
            }
        } else {
            self.gizmo_tools(ui);
            self.authoring.views.rotate = self.authoring.comp_gizmo.rotate;
        }
    }

    pub(super) fn four_views(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, doc: &Document) {
        aetherflow_headless::workflows::with_material_book_scope(doc,|doc|self.four_views_scoped(ui,ctx,doc));
    }
    fn four_views_scoped(&mut self, ui:&mut egui::Ui,ctx:&egui::Context,doc:&Document){
        let area = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        ui.allocate_rect(area, egui::Sense::hover());
        self.ux.viewer_rect = Some(area);
        self.ux.viewer_layer = Some(ui.layer_id());
        self.authoring.views.quadrants=[None;4];
        if self.authoring.views.drag.as_ref().is_some_and(|d| {
            d.session != self.session.session_id() || d.revision != self.session.revision()
        }) || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.authoring.views.drag = None;
        }
        if let Some(d) = &mut self.authoring.views.drag {
            if let Some(p) = ctx.pointer_hover_pos() {
                d.current = p;
            }
        }
        let c = doc.composition();
        let time = self.time();
        let source=std::ptr::eq(doc,self.session.document()).then(||self.session.shared_document());
        let mut authored=std::mem::take(&mut self.authoring.views.authored_cages);
        authored.reset_for(source.as_ref(),time);
        let mut cages=PaintCages::default();
        // Resolve ordered active layers once; a solo Camera need not evaluate
        // any orthographic cage. Orthographic view projection is per-pane.
        let ordered_ortho=if self.authoring.views.full_view!=Some(0){
            let by_id:HashMap<_,_>=c.layers.iter().map(|l|(l.id.as_str(),l)).collect();
            c.layer_order.iter().filter_map(|id|by_id.get(id.as_str()).copied())
                .filter(|l|l.scene_3d&&l.camera.is_none()&&evaluate::layer_enabled_in_scope(doc,l,time)).collect::<Vec<_>>()
        }else{Vec::new()};
        let camera = c
            .layers
            .iter()
            .find(|l| l.camera.is_some() && self.selected_ids().contains(&l.id))
            .or_else(|| {
                c.layers
                    .iter()
                    .find(|l| l.camera.is_some() && evaluate::layer_active(l, time))
            });

        let interaction_view = self
            .authoring
            .views
            .drag
            .as_ref()
            .map(|d| d.view)
            .or_else(|| self.authoring.views.editor.drag.as_ref().map(|_| 0))
            .or_else(|| {
                self.authoring
                    .views
                    .navigation
                    .iter()
                    .position(|n| n.drag.is_some())
            });
        for view in 0..4 {
            if self.authoring.views.full_view.is_some_and(|v| v != view) {
                continue;
            }
            let min = area.min
                + egui::vec2(
                    (view % 2) as f32 * area.width() * 0.5,
                    (view / 2) as f32 * area.height() * 0.5,
                );
            let rect = if self.authoring.views.full_view.is_some() {
                area.shrink(2.)
            } else {
                Rect::from_min_size(min, area.size() * 0.5).shrink(2.)
            };
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, 0., Color32::from_rgb(15, 18, 23));
            painter.text(
                rect.min + egui::vec2(7., 5.),
                egui::Align2::LEFT_TOP,
                [
                    if self.authoring.views.editor.pilot.is_some() {
                        if self.authoring.views.editor.pilot_orbit {"Active Camera · PILOT · Orbit drag"} else {"Active Camera · PILOT · Select"}
                    } else if self.authoring.views.editor.enabled {
                        "Editor Perspective"
                    } else {
                        "Active Camera"
                    },
                    "Front · orthographic",
                    "Side · orthographic",
                    "Top · orthographic",
                ][view],
                egui::FontId::proportional(12.),
                Color32::LIGHT_GRAY,
            );
            let content = Rect::from_min_max(
                rect.min + egui::vec2(0., 24.),
                rect.max - egui::vec2(0., 20.),
            );
            self.authoring.views.quadrants[view]=Some((rect,ui.layer_id()));
            if view==0{self.authoring.views.camera_points=Some([content.width(),content.height()]);}
            let hovered = ctx
                .pointer_hover_pos()
                .is_some_and(|p| rect.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id()));
            if hovered && interaction_view.is_none_or(|active| active == view) {
                self.authoring.views.focus = view;
            }
            let tap=if self.smart_viewer_is_node(){view_navigation::HandTap::Node}else{view_navigation::HandTap::Timeline};
            let hand=view_navigation::space_hand_canvas(ui,content,("four-view",view),tap);
            self.authoring.views.navigation[view].pan+=hand.delta;
            self.authoring.views.navigation[view].viewport=Some((content,ui.layer_id()));
            let navigating = if hand.busy {
                // In Pilot this shifts the displayed canvas only; the editor
                // camera input path is deliberately not invoked.
                true
            } else if interaction_view.is_some_and(|active| active != view) {
                false
            } else if view==0 && self.authoring.views.drag.is_none()&&!self.gizmo_active(){
                let dedicated=self.authored_camera_input(ui,content);
                if dedicated||self.authoring.views.editor.enabled||self.authoring.views.editor.pilot.is_some(){dedicated}
                else{self.authoring.views.navigation[0].interact_without_hand(ui,content,self.alpha.tool)}
            } else if self.authoring.views.drag.is_none() && !self.gizmo_active() {
                self.authoring.views.navigation[view].interact_without_hand(ui, content, self.alpha.tool)
            } else {
                false
            };
            let focal=camera.and_then(|l|l.camera.as_ref()).map_or(c.width.max(c.height)as f64*1.5,|v|v.zoom);
            if !(view==0&&self.authoring.views.editor.enabled)&&!navigating&&hovered&&self.authoring.views.focus==view
                &&!ctx.egui_wants_keyboard_input()&&ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::F)){
                self.frame_selected_quadrant(doc,view,content,focal);
            }
            if self.authoring.views.focus == view {
                painter.rect_stroke(
                    rect,
                    0.,
                    egui::Stroke::new(1.5, Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
            }
            let expand_rect = Rect::from_min_size(
                egui::pos2(rect.right() - 27., rect.top()),
                egui::vec2(25., 22.),
            );
            let expand = ui.put(expand_rect, egui::Button::new(""));
            icons::paint(ui, expand_rect, icons::Icon::FourViews, Color32::LIGHT_GRAY);
            if expand
                .on_hover_text("Expand this viewport / restore four views")
                .clicked()
            {
                self.authoring.views.tilde_return_to_dock=false;
                self.authoring.views.full_view = if self.authoring.views.full_view.is_some() {
                    None
                } else {
                    Some(view)
                };
            }
            let fit_rect = Rect::from_min_size(
                egui::pos2(rect.right() - 57., rect.top()),
                egui::vec2(25., 22.),
            );
            let divider=rect.right()-29.;painter.line_segment([egui::pos2(divider,rect.top()+6.),egui::pos2(divider,rect.top()+16.)],egui::Stroke::new(1.,Color32::from_gray(70)));
            let fit = ui.put(fit_rect, egui::Button::new(""));
            icons::paint(ui, fit_rect, icons::Icon::Fit, Color32::LIGHT_GRAY);
            if fit.on_hover_text("Frame selected objects · F (inspection only)").clicked(){
                self.frame_selected_quadrant(doc,view,content,focal);
            }
            let zoom = self.authoring.views.navigation[view].zoom;
            let pan = self.authoring.views.navigation[view].pan;
            if view == 0 {
                let editor_view=self.editor_view();
                let current = self.shown_editor == editor_view;
                // Native render worker already owns the next exact camera
                // pose. During a camera gesture or mismatched held camera
                // image there is no valid current-pose hit testing. Do not
                // clone+validate the entire scene a second time per UI paint.
                let camera_hold=self.authoring.views.editor.drag.is_some()||!current;
                let _pane_cpu=aetherflow_headless::profile_capture::scope("Studio / camera pane");
                let view_doc=if camera_hold||editor_view.is_none(){
                    std::borrow::Cow::Borrowed(doc)
                }else{
                    let _prepare=aetherflow_headless::profile_capture::scope("Studio / camera guide document prepare");
                    match self.preview_camera_document(doc){
                        Ok(work)=>std::borrow::Cow::Owned(work),
                        Err(e)=>{painter.text(content.left_top(),egui::Align2::LEFT_TOP,e.to_string(),egui::FontId::proportional(11.),Color32::YELLOW);continue;}
                    }
                };
                if !current {
                    painter.text(
                        content.left_top(),
                        egui::Align2::LEFT_TOP,
                        "Updating view…",
                        egui::FontId::proportional(11.),
                        Color32::GRAY,
                    );
                }

                if let Some(texture_id) = self.gizmo_display_texture(doc,1)
                    .or_else(||self.viewer_preview_texture_id(doc))
                {
                    let scale = (content.width() / c.width as f32)
                        .min(content.height() / c.height as f32)
                        * zoom;
                    let size = egui::vec2(c.width as f32, c.height as f32) * scale;
                    let r = Rect::from_center_size(content.center() + pan, size);
                    let preview_painter=painter.with_clip_rect(content);
                    view_navigation::paint_backdrop(&preview_painter,r,view_navigation::backdrop(self.viewer_checker,project_properties::background(doc)));
                    preview_painter.image(
                        texture_id,
                        r,
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    if camera_hold{
                        // Keep the last completed actual image and truthful
                        // activity strip, without stale geometry guides or
                        // competing overlay renders. Object gestures on a
                        // stable camera still use the ordinary route below.
                        aetherflow_headless::profile_capture::count("Studio / camera hold guide evaluations skipped",1);
                        if let Some(quality)=self.composition_render_activity_quality(){
                            super::transport::viewer_render_activity_at_quality(&painter,content,quality);
                        }
                        continue;
                    }
                    self.paint_wireframe_overlay(ui,doc,r,content);
                    let _guide_cpu=aetherflow_headless::profile_capture::scope("Studio / camera pane guides and picks");
                    self.paint_layer_bounds_inner(
                        &painter.with_clip_rect(content),
                        &view_doc,
                        r.min,
                        scale,
                        true,
                    );
                    let selected_ids=self.selected_ids();
                    let camera_projection=aetherflow_headless::scene3d::SelectionProjection::new(&view_doc,time).ok();
                    for l in c
                        .layers
                        .iter()
                        .filter(|l| {
                            self.viewport_3d_controls&&current
                                && l.scene_3d
                                && evaluate::layer_enabled_in_scope(doc,l,time)
                                && (l.light.is_some() || selected_ids.contains(&l.id))
                        })
                    {
                        let selected = self.viewport_3d_controls&&selected_ids.contains(&l.id);
                        if l.light.is_some(){
                            let shown=self.gizmo_candidate(l,ctx);
                            if let Some(marker)=light_marker_in_document(doc,&shown,time,|p|{
                                camera_projection.as_ref().and_then(|camera|camera.project(p))
                                    .map(|q|r.min+egui::vec2(q[0] as f32,q[1] as f32)*scale)
                            }){
                                marker.paint(&painter.with_clip_rect(content),selected);
                                #[cfg(test)]
                                ctx.data_mut(|d|d.insert_temp(egui::Id::new(("light-marker",view,&l.id)),marker.bounds));
                            }
                            continue;
                        }
                        if self.gizmo_dragging_layer(&l.id) && !navigating {
                            // The one candidate cage is painted by projected_gizmo.
                            continue;
                        }
                        if let Some(cage)=authored.authored(&mut cages,doc,l,time){
                            let (vertices,edges,_)=cage.as_ref();
                            let points:Vec<_>=vertices.iter().map(|p|camera_projection.as_ref().and_then(|camera|camera.project(*p))
                                .map(|p|r.min+egui::vec2(p[0] as f32,p[1] as f32)*scale)).collect();
                            for &[a,b] in edges{
                                if let(Some(a),Some(b))=(points[a],points[b]){
                                    painter.with_clip_rect(content).line_segment(
                                        [a,b],
                                        egui::Stroke::new(
                                            if selected { 1.5 } else { 1.0 },
                                            if selected {
                                                Color32::LIGHT_BLUE
                                            } else {
                                                Color32::from_gray(160)
                                            },
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    self.paint_volume_domain(ui,&view_doc,content,|p|aetherflow_headless::scene3d::project_point(&view_doc,p,time).ok().flatten().map(|q|r.min+egui::vec2(q[0] as f32,q[1] as f32)*scale));
                    let field_pending=self.viewport_3d_controls&&self.has_selected_native_field(doc)&&self.shown!=Some((self.session.session_id(),self.session.revision(),self.frame));
                    let gizmo_busy = if current && !navigating && field_pending {
                        let held=self.shown.filter(|(sid,rev,_)|*sid==self.session.session_id()&&*rev==self.session.revision()
                            &&self.preview_composition.as_ref()==Some(&c.id)&&self.shown_editor==self.editor_view())
                            .and_then(|(_,_,frame)|evaluate::frame_time(c,frame).ok()).unwrap_or(time);
                        self.paint_held_native_field(ui,ctx,&view_doc,r.min,scale,content,1,held);
                        true // don't deselect or author on a held field guide
                    }else if current && !navigating {
                        self.projected_gizmo(ui, ctx, &view_doc, r.min, scale, content, 1, &|p| {
                            aetherflow_headless::scene3d::project_point(&view_doc, p, time)
                                .ok()
                                .flatten()
                                .map(|p| r.min + egui::vec2(p[0] as f32, p[1] as f32) * scale)
                        })
                    } else {
                        false
                    };
                    let response = ui.interact(
                        content,
                        ui.id().with("camera-view-select"),
                        egui::Sense::click(),
                    );
                    if current && !navigating && !self.dialog_open() {
                        if let Some(payload) = response.dnd_release_payload::<super::shader_panel::Entry>() {
                            if let Some(p) = ctx.pointer_hover_pos() {
                                let point=[((p.x-r.left())/scale) as f64,((p.y-r.top())/scale) as f64];
                                if let Some(l)=c.layer_order.iter().rev().filter_map(|id|c.layers.iter().find(|l|&l.id==id))
                                    .find(|l|l.scene_3d&&evaluate::layer_enabled_in_scope(doc,l,time)&&self.hit_layer(&view_doc,l,point)) {
                                    self.assign_material_entry(&payload,&[l.id.clone()],None);
                                }
                            }
                        }
                    }
                    if response.clicked() && !navigating && current && !gizmo_busy {
                        if let Some(p) = response.interact_pointer_pos() {
                            if let Some(id)=self.pick_live_volume_domain(ui,&view_doc,p,false,&|q|{
                                aetherflow_headless::scene3d::project_point(&view_doc,q,time).ok().flatten()
                                    .map(|q|r.min+egui::vec2(q[0] as f32,q[1] as f32)*scale)
                            }){
                                self.select_with_modifiers(&id,ctx.input(|i|i.modifiers));
                                continue;
                            }
                            let point = [
                                ((p.x - r.left()) / scale) as f64,
                                ((p.y - r.top()) / scale) as f64,
                            ];
                            if let Some(l) = c
                                .layer_order
                                .iter()
                                .rev()
                                .filter_map(|id| c.layers.iter().find(|l| &l.id == id))
                                .find(|l| {
                                    // Lights and other non-rendering controls are still
                                    // valid visible scene objects for viewport selection.
                                    l.scene_3d
                                        && evaluate::layer_enabled_in_scope(doc,l,time)
                                        && (self.hit_layer(&view_doc, l, point)
                                            || light_marker_in_document(doc,l,time,|q|{
                                                aetherflow_headless::scene3d::project_point(&view_doc,q,time).ok().flatten()
                                                    .map(|q|r.min+egui::vec2(q[0] as f32,q[1] as f32)*scale)
                                            }).is_some_and(|marker|marker.bounds.contains(p)))
                                })
                            {
                                self.select_with_modifiers(&l.id, ctx.input(|i| i.modifiers));
                            } else {
                                self.deselect_layers();
                            }
                        }
                    }
                }else if !camera_hold&&!navigating&&self.has_selected_native_field(doc){
                    let scale=(content.width()/c.width as f32).min(content.height()/c.height as f32)*zoom;
                    let size=egui::vec2(c.width as f32,c.height as f32)*scale;
                    let r=Rect::from_center_size(content.center()+pan,size);
                    self.paint_held_native_field(ui,ctx,&view_doc,r.min,scale,content,1,time);
                }
                if !navigating && !self.authoring.views.editor.enabled
                    && camera.is_none()
                    && ui
                        .put(
                            Rect::from_center_size(content.center(), egui::vec2(120., 24.)),
                            egui::Button::new("Add Camera"),
                        )
                        .clicked()
                {
                    self.new_camera();
                }
                if let Some(quality)=self.composition_render_activity_quality(){
                    super::transport::viewer_render_activity_at_quality(&painter, content, quality);
                }
                continue;
            }
            let (a, b, _) = axes(view);

            let center = [c.width as f64 * 0.5, c.height as f64 * 0.5, focal * 0.5];
            let scale = (content.width() / ((c.width.max(c.height) as f64 + focal) * 1.25) as f32)
                .min(content.height() / ((c.width.max(c.height) as f64 + focal) * 1.25) as f32)
                * zoom;
            let project = |p: [f64; 3]| {
                content.center()
                    + egui::vec2((p[a] - center[a]) as f32, (p[b] - center[b]) as f32) * scale
                    + pan
            };
            self.paint_unselected_live_volume_domains(ui,doc,content,&|p|Some(project(p)));
            self.paint_volume_domain(ui,doc,content,|p|Some(project(p)));
            let mut picks = Vec::new();let selected_ids=self.selected_ids();
            for &l in &ordered_ortho {
                let mut shown=if self.gizmo_active(){std::borrow::Cow::Owned(self.gizmo_candidate(l,ctx))}
                    else{std::borrow::Cow::Borrowed(l)};
                if let Some(d)=self.authoring.views.drag.as_ref().filter(|d|d.layer.id==l.id){
                    let shown=shown.to_mut();
                    shown.object_transform=Some(candidate(d,time));
                    shown.tracks.retain(|t|!t.property.starts_with("object"));
                }
                if l.light.is_some(){
                    if !self.viewport_3d_controls{continue;}
                    if let Some(marker)=light_marker_in_document(doc,&shown,time,|p|Some(project(p))){
                        marker.paint(&painter.with_clip_rect(content),selected_ids.contains(&l.id));
                        picks.push((l,marker.bounds));
                        #[cfg(test)]
                        ctx.data_mut(|d|d.insert_temp(egui::Id::new(("light-marker",view,&l.id)),marker.bounds));
                    }
                    continue;
                }
                let cage=if shown.as_ref()==l{authored.authored(&mut cages,doc,l,time)}
                    else{aetherflow_headless::scene3d::selection_geometry(doc,&shown,time).ok().map(Arc::new)};
                if let Some(cage)=cage{
                    let (vertices,edges,_pivot)=cage.as_ref();
                    let points:Vec<_>=vertices.iter().copied().map(project).collect();
                    let bounds=points.iter().fold(Rect::NOTHING,|r,p|r.union(Rect::from_center_size(*p,egui::Vec2::splat(1.)))).expand(5.);
                    // A cage entirely outside the clipped pane cannot be
                    // seen or picked here. Inside/overlapping cages retain
                    // their exact authored order and native edge topology.
                    if !bounds.intersects(content){continue;}
                    let paint = painter.with_clip_rect(content);
                    let selected = self.viewport_3d_controls&&selected_ids.contains(&l.id);
                    for &[a,b] in edges {
                        if self.gizmo_dragging_layer(&l.id) && !navigating {continue;}
                        paint.line_segment(
                            [points[a], points[b]],
                            egui::Stroke::new(
                                if selected { 1.8 } else { 1. },
                                if selected {
                                    Color32::LIGHT_BLUE
                                } else {
                                    Color32::from_gray(120)
                                },
                            ),
                        );
                    }
                    picks.push((l, bounds));
                }
            }
            let gizmo_busy = if !navigating {
                self.projected_gizmo(
                    ui,
                    ctx,
                    doc,
                    content.min,
                    scale,
                    content,
                    (view + 1) as u8,
                    &|p| Some(project(p)),
                )
            } else {
                false
            };
            if !navigating && !self.dialog_open() && ctx.input(|i|i.pointer.any_released()) {
                if let Some(p)=ctx.pointer_hover_pos().filter(|p|content.contains(*p)) {
                    if let Some(payload)=egui::DragAndDrop::take_payload::<super::shader_panel::Entry>(ctx) {
                        if let Some((l,_))=picks.iter().rev().find(|(_,r)|r.contains(p)) {
                            self.assign_material_entry(&payload,&[l.id.clone()],None);
                        }
                    }
                }
            }
            if let Some(p) = ctx.pointer_hover_pos().filter(|p| content.contains(*p)) {
                if !navigating
                    && !gizmo_busy
                    && ctx.input(|i| i.pointer.primary_pressed())
                    && self.authoring.views.drag.is_none()
                {
                    // Leave existing gizmo hit targets to egui; pick cages elsewhere.
                    let near_gizmo = self.viewport_3d_controls&&self.alpha.tool == alpha::Tool::Select && self.selected_ids().iter().any(|id| {
                        c.layers
                            .iter()
                            .find(|l| &l.id == id && evaluate::layer_enabled_in_scope(doc,l,time))
                            .and_then(|l| {
                                aetherflow_headless::scene3d::selection_geometry(doc, l, time).ok()
                            })
                            .is_some_and(|(_, _, pivot)| {
                                Rect::from_min_max(
                                    project(pivot)
                                        - egui::Vec2::splat(if self.authoring.views.rotate {
                                            38.
                                        } else {
                                            12.
                                        }),
                                    project(pivot) + egui::Vec2::splat(55.),
                                )
                                .contains(p)
                            })
                    });
                    if let Some(id)=self.pick_live_volume_domain(ui,doc,p,true,&|q|Some(project(q))){
                        self.select_with_modifiers(&id,ctx.input(|i|i.modifiers));
                    }else if !near_gizmo {
                        if let Some((l, _)) = picks.iter().rev().find(|(_, r)| r.contains(p)) {
                            self.select_with_modifiers(&l.id, ctx.input(|i| i.modifiers));
                        } else {
                            self.deselect_layers();
                        }
                    }
                }
            }
            if let Some(camera) = camera.filter(|_|self.viewport_3d_controls) {
                let object = self
                    .authoring
                    .views
                    .drag
                    .as_ref()
                    .filter(|d| d.layer.id == camera.id)
                    .map_or_else(
                        || aetherflow_headless::rigging::evaluated_transform(&doc,camera,time).unwrap().unwrap(),
                        |d| candidate(d, time),
                    );
                let painter = painter.with_clip_rect(content);
                let origin = project(object.position);
                let stroke = egui::Stroke::new(1., Color32::from_rgb(235, 185, 85));
                let mut corners = vec![];
                for p in [
                    [-(c.width as f64) * 0.5, -(c.height as f64) * 0.5, -focal],
                    [c.width as f64 * 0.5, -(c.height as f64) * 0.5, -focal],
                    [c.width as f64 * 0.5, c.height as f64 * 0.5, -focal],
                    [-(c.width as f64) * 0.5, c.height as f64 * 0.5, -focal],
                ] {
                    let q = rotate(p, object.rotation);
                    let target = project([
                        q[0] + object.position[0],
                        q[1] + object.position[1],
                        q[2] + object.position[2],
                    ]);
                    painter.line_segment([origin, target], stroke);
                    corners.push(target);
                }
                corners.push(corners[0]);
                painter.add(egui::Shape::line(corners, stroke));
                painter.circle_filled(origin, 4., Color32::YELLOW);
                ui.painter().with_clip_rect(rect).text(
                    rect.left_bottom() + egui::vec2(6., -3.),
                    egui::Align2::LEFT_BOTTOM,
                    format!(
                        "AOV {:.1}° H / {:.1}° V · Shift-drag rotates",
                        2. * (c.width as f64 / (2. * focal)).atan().to_degrees(),
                        2. * (c.height as f64 / (2. * focal)).atan().to_degrees()
                    ),
                    egui::FontId::proportional(10.),
                    Color32::GRAY,
                );
                let response = ui.interact(
                    Rect::from_center_size(origin, egui::vec2(16., 16.)).intersect(content),
                    ui.id().with(("camera-pick", view)),
                    egui::Sense::click(),
                );
                if response.clicked() && !navigating {
                    self.select_layer(&camera.id);
                }
                if self.selected_ids().contains(&camera.id) && !navigating && !aetherflow_headless::rigging::owns(doc,&camera.id) {
                    self.spatial_gizmo(ui, ctx, doc, camera, view, origin, content, scale, time);
                }
            }
        }
        if ctx.input(|i| i.pointer.primary_released()) {
            if let Some(d) = self.authoring.views.drag.take() {
                let next = candidate(&d, time);
                let properties = if d.rotate {
                    [
                        ("objectRotationX", next.rotation[0]),
                        ("objectRotationY", next.rotation[1]),
                        ("objectRotationZ", next.rotation[2]),
                    ]
                } else {
                    [
                        ("objectPositionX", next.position[0]),
                        ("objectPositionY", next.position[1]),
                        ("objectPositionZ", next.position[2]),
                    ]
                };
                self.apply(
                    properties
                        .into_iter()
                        .map(|(p, v)| {
                            editor::property(&d.layer, p, serde_json::json!(v), time, false)
                        })
                        .collect(),
                );
            }
        }
        if self.authoring.views.drag.is_some() {
            ctx.request_repaint();
        }
        // If native edits occurred during the paint, discard old authored
        // entries instead of exposing them to the next revision.
        if source.as_ref().is_some_and(|d|std::ptr::eq(d.as_ref(),self.session.document()))&&self.time()==time{
            self.authoring.views.authored_cages=authored;
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn spatial_gizmo(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
        layer: &Layer,
        view: usize,
        origin: egui::Pos2,
        content: Rect,
        scale: f32,
        _time: Time,
    ) {
        let (a, b, _) = axes(view);
        let painter = ui.painter().with_clip_rect(content);
        let mut begin = None;
        if self.authoring.views.rotate {
            painter.circle_stroke(
                origin,
                32.,
                egui::Stroke::new(2., Color32::from_rgb(230, 185, 90)),
            );
            painter.text(
                origin + egui::vec2(0., -37.),
                egui::Align2::CENTER_BOTTOM,
                format!("Rotate {}", ["X", "Y", "Z"][axes(view).2]),
                egui::FontId::proportional(11.),
                Color32::LIGHT_GRAY,
            );
            if ui
                .interact(
                    Rect::from_center_size(origin, egui::vec2(70., 70.)).intersect(content),
                    ui.id().with(("rotation-ring", &layer.id, view)),
                    egui::Sense::drag(),
                )
                .on_hover_text(
                    "Drag horizontally to rotate; each view controls its perpendicular axis",
                )
                .drag_started()
            {
                begin = Some(None);
            }
        }
        for (axis, dir) in [(a, egui::vec2(1., 0.)), (b, egui::vec2(0., 1.))]
            .into_iter()
            .filter(|_| !self.authoring.views.rotate)
        {
            let color = [
                Color32::LIGHT_RED,
                Color32::LIGHT_GREEN,
                Color32::LIGHT_BLUE,
            ][axis];
            let end = origin + dir * 42.;
            painter.arrow(origin, dir * 42., egui::Stroke::new(2., color));
            painter.text(
                end + egui::vec2(3., 3.),
                egui::Align2::LEFT_TOP,
                ["X", "Y", "Z"][axis],
                egui::FontId::monospace(11.),
                color,
            );
            let response = ui.interact(
                Rect::from_center_size(
                    origin + dir * 29.,
                    egui::vec2(
                        if axis == a { 34. } else { 12. },
                        if axis == a { 12. } else { 34. },
                    ),
                )
                .intersect(content),
                ui.id().with(("object-axis", &layer.id, view, axis)),
                egui::Sense::drag(),
            );
            if response.drag_started() {
                begin = Some(Some(axis));
            }
        }
        let response = ui.interact(
            Rect::from_center_size(origin, egui::vec2(16., 16.)).intersect(content),
            ui.id().with(("object-center", &layer.id, view)),
            egui::Sense::click_and_drag(),
        );
        if response.clicked() {
            self.select_layer(&layer.id);
        }
        if response.drag_started() {
            begin = Some(None);
        }
        if let Some(axis) = begin {
            if let Some(p) = ctx.input(|i| i.pointer.press_origin()) {
                self.select_layer(&layer.id);
                self.authoring.views.drag = Some(Drag {
                    layer: layer.clone(),
                    view,
                    start: p,
                    current: ctx.pointer_hover_pos().unwrap_or(p),
                    scale,
                    rotate: self.authoring.views.rotate || ctx.input(|i| i.modifiers.shift),
                    axis,
                    mesh: layer.source.as_ref().is_some_and(|id| {
                        doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh")
                    }),
                    session: self.session.snapshot().session_id,
                    revision: self.session.revision(),
                });
                self.playing = false;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_view_authored_cages_reject_new_revision_and_time(){
        let(doc,id)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let doc=Arc::new(doc);let time=Time::new(0,1).unwrap();let mut cache=AuthoredCages::default();
        cache.reset_for(Some(&doc),time);
        let layer=doc.composition().layers.iter().find(|l|l.id==id).unwrap();
        let first=cache.authored(&mut PaintCages::default(),&doc,layer,time).unwrap();
        let shared=cache.authored(&mut PaintCages::default(),&doc,layer,time).unwrap();
        assert!(Arc::ptr_eq(&first,&shared));
        let later=Time::new(1,24).unwrap();cache.reset_for(Some(&doc),later);
        assert!(cache.cages.is_empty());
        let later_cage=cache.authored(&mut PaintCages::default(),&doc,layer,later).unwrap();
        assert!(!Arc::ptr_eq(&first,&later_cage));assert_eq!(*first,*later_cage);
        let mut edited=doc.as_ref().clone();
        edited.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().object_transform.as_mut().unwrap().position[0]+=300.;
        let edited=Arc::new(edited);cache.reset_for(Some(&edited),time);assert!(cache.cages.is_empty());
        let layer=edited.composition().layers.iter().find(|l|l.id==id).unwrap();
        let moved=cache.authored(&mut PaintCages::default(),&edited,layer,time).unwrap();
        assert_ne!(first.2,moved.2);
        cache.reset_for(None,time);assert!(cache.cages.is_empty());
        let mut local=PaintCages::default();let a=cache.authored(&mut local,&edited,layer,time).unwrap();
        let b=cache.authored(&mut local,&edited,layer,time).unwrap();
        assert!(Arc::ptr_eq(&a,&b));assert!(cache.cages.is_empty());
    }
    #[test]
    fn actual_f_key_each_quadrant_frames_native_selection_only(){
        let(tx,_)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(8);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let(doc,id,camera)=animated_active_camera_safety_fixture();
        s.session=Session::new(doc.clone()).unwrap();s.select_layer(&id);s.authoring.views.enabled=true;
        let ctx=egui::Context::default();let before=s.session.snapshot();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,640.))),events,focused:true,..Default::default()},|ui|s.four_views(ui,&ctx,&doc));};
        draw(&mut s,vec![]);
        for view in 0..4{
            s.authoring.views.navigation[view].zoom=0.15;s.authoring.views.navigation[view].pan=egui::vec2(53.,-28.);
            let others=std::array::from_fn::<_,4,_>(|i|(s.authoring.views.navigation[i].zoom,s.authoring.views.navigation[i].pan));
            let p=s.authoring.views.quadrants[view].unwrap().0.center();draw(&mut s,vec![egui::Event::PointerMoved(p)]);
            let key=|pressed|egui::Event::Key{key:egui::Key::F,physical_key:None,pressed,repeat:false,modifiers:Default::default()};
            draw(&mut s,vec![key(true)]);draw(&mut s,vec![key(false)]);
            let after=std::array::from_fn::<_,4,_>(|i|(s.authoring.views.navigation[i].zoom,s.authoring.views.navigation[i].pan));
            assert_ne!(others[view],after[view],"F did not frame viewport {view}");for i in 0..4{if i!=view{assert_eq!(after[i],others[i]);}}
            assert_eq!(s.session.revision(),before.revision);assert_eq!(s.session.document(),&before.document);assert!(s.selected_ids().contains(&id));
            assert_eq!(aetherflow_headless::scene_render_settings::active_camera(s.session.document(),s.time()).unwrap().id,camera);
        }
    }

    #[test]
    fn actual_four_view_area_light_move_and_extent() {
        use aetherflow_headless::scene_lights::{self,Kind};
        exercise_light_move(Kind::Area);
        let (doc,id)=scene_lights::create(&editor::blank(),Kind::Area).unwrap();
        let mut layer=doc.composition().layers.iter().find(|l|l.id==id).unwrap().clone();
        layer.object_transform.as_mut().unwrap().position=[0.;3];
        layer.object_transform.as_mut().unwrap().rotation=[0.;3];
        let source=layer.light.as_mut().unwrap();source.area_width=64.;source.area_height=22.;
        let marker=light_marker(&layer,Time::new(0,1).unwrap(),|p|Some(egui::pos2(p[0] as f32,p[1] as f32))).unwrap();
        assert_eq!(marker.cone[0],[egui::pos2(-32.,-11.),egui::pos2(32.,-11.)]);
    }
    #[test]
    fn composition_marker_hit_uses_stroke_not_whole_cone_or_rectangle(){
        use aetherflow_headless::scene_lights::{self,Kind,AreaShape};
        let t=Time::new(0,1).unwrap();
        for kind in [Kind::Area,Kind::Spot,Kind::Point,Kind::Directional,Kind::Ambient]{
            let (doc,id)=scene_lights::create(&editor::blank(),kind).unwrap();
            let mut l=doc.composition().layers.iter().find(|l|l.id==id).unwrap().clone();
            let tr=l.object_transform.as_mut().unwrap();tr.position=[0.;3];tr.rotation=[0.,33.,0.];
            let source=l.light.as_mut().unwrap();source.area_width=160.;source.area_height=100.;
            let project=|p:[f64;3]|Some(egui::pos2(p[0] as f32,p[1] as f32));
            let m=light_marker(&l,t,project).unwrap();
            assert!(m.hit_distance(egui::Pos2::ZERO).is_some());
            assert!(m.hit_distance(egui::pos2(1000.,1000.)).is_none());
            match kind{
                Kind::Area=>{
                    let midpoint=m.cone[0][0]+(m.cone[0][1]-m.cone[0][0])*0.5;
                    assert!(m.hit_distance(midpoint+egui::vec2(0.,3.)).is_some());
                    assert!(m.hit_distance(egui::pos2(20.,20.)).is_none());
                    l.light.as_mut().unwrap().area_shape=AreaShape::Disk;
                    let disk=light_marker(&l,t,project).unwrap();
                    let mid=disk.cone[10][0]+(disk.cone[10][1]-disk.cone[10][0])*0.5;
                    assert!(disk.hit_distance(mid).is_some());
                    assert!(disk.hit_distance(egui::pos2(20.,20.)).is_none());
                }
                Kind::Spot=>{let segment=m.cone.iter().max_by(|a,b|a[0].distance(m.origin).total_cmp(&b[0].distance(m.origin))).unwrap();assert!(m.hit_distance(segment[0]).is_some());}
                Kind::Point=>assert!(m.hit_distance(egui::pos2(12.,0.)).is_some()),
                Kind::Directional=>{let d=m.direction.unwrap();assert!(m.hit_distance(m.origin+d*25.).is_some());}
                Kind::Ambient=>assert!(m.hit_distance(egui::pos2(0.,12.)).is_some()),
            }
        }
    }

    #[test]
    fn area_shape_marker_matches_physical_rotated_emitter_basis(){
        use aetherflow_headless::scene_lights::{self,Kind,AreaShape};
        let (mut doc,id)=scene_lights::create(&editor::blank(),Kind::Area).unwrap();
        editor::feature(&mut doc,scene_lights::AREA_SHAPES_FEATURE);
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        let tr=l.object_transform.as_mut().unwrap();tr.position=[0.;3];tr.rotation=[15.,35.,45.];
        let source=l.light.as_mut().unwrap();source.area_width=84.;source.area_height=35.;
        let time=Time::new(0,1).unwrap();
        for shape in [AreaShape::Rectangle,AreaShape::Square,AreaShape::Disk]{
            doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().light.as_mut().unwrap().area_shape=shape;
            let emitter=scene_lights::resolved(&doc,time).unwrap()[0].area.unwrap();
            let layer=doc.composition().layers.iter().find(|l|l.id==id).unwrap();
            for (a,b) in [(0,1),(0,2),(2,1)]{
                let project=|p:[f64;3]|Some(egui::pos2(p[a] as f32,p[b] as f32));
                let marker=light_marker(layer,time,project).unwrap();
                if shape==AreaShape::Disk{
                    assert_eq!(marker.cone.len(),49);
                    for i in 0..48{
                        let angle=std::f64::consts::TAU*i as f64/48.;
                        let expected=project(std::array::from_fn(|j|0.5*(emitter.u[j]*angle.cos()+emitter.v[j]*angle.sin()))).unwrap();
                        assert!(marker.cone[i][0].distance(expected)<0.0001);
                    }
                }else{
                    assert_eq!(marker.cone.len(),5);
                    let start=project(std::array::from_fn(|j|-(emitter.u[j]+emitter.v[j])*0.5)).unwrap();
                    let end=project(std::array::from_fn(|j|(emitter.u[j]-emitter.v[j])*0.5)).unwrap();
                    assert!(marker.cone[0][0].distance(start)<0.0001&&marker.cone[0][1].distance(end)<0.0001);
                }
            }
        }
    }
    #[test]
    fn projected_spotlight_uses_local_negative_z_and_full_aperture() {
        use aetherflow_headless::scene_lights::{self, Kind};
        let (doc,id) = scene_lights::create(&editor::blank(), Kind::Spot).unwrap();
        let mut layer = doc.composition().layers.iter().find(|l| l.id == id).unwrap().clone();
        layer.object_transform.as_mut().unwrap().position = [0.;3];
        layer.object_transform.as_mut().unwrap().rotation = [0.,90.,0.];
        let light = layer.light.as_mut().unwrap();
        light.distance = 100.;
        light.cone_angle = 60.;
        light.cone_feather = 50.;
        let m = light_marker(&layer,Time::new(0,1).unwrap(),|p|Some(egui::pos2(p[0] as f32,p[1] as f32))).unwrap();
        assert_eq!(m.cone.len(),68);
        assert!(m.cone.iter().all(|s| (s[1].x + 86.60254).abs() < 0.001));
        assert!(m.cone.iter().any(|s| (s[1].y - 50.).abs() < 0.001));
        assert!(m.cone.iter().any(|s| (s[1].y - 23.20508).abs() < 0.001));
    }
    #[test]
    fn four_view_light_markers_match_type_direction_and_screen_pick(){
        use aetherflow_headless::scene_lights::Kind;
        let (doc,point)=aetherflow_headless::scene_lights::create(&editor::blank(),Kind::Point).unwrap();
        let (mut doc,directional)=aetherflow_headless::scene_lights::create(&doc,Kind::Directional).unwrap();
        let c=doc.composition_mut();
        let w=c.width as f64;let h=c.height as f64;
        for l in &mut c.layers{
            if l.id==point{l.object_transform.as_mut().unwrap().position=[w*0.12,h*0.18,500.];}
            if l.id==directional{
                let t=l.object_transform.as_mut().unwrap();
                t.position=[w*0.88,h*0.82,500.];
                t.rotation=[0.,90.,0.];
            }
        }
        doc.validate().unwrap();
        let time=Time::new(0,1).unwrap();
        let project=|p:[f64;3]|Some(egui::pos2(p[0] as f32,p[1] as f32));
        let l=|id:&str|doc.composition().layers.iter().find(|l|l.id==id).unwrap();
        let point_marker=light_marker(l(&point),time,project).unwrap();
        let dir_marker=light_marker(l(&directional),time,project).unwrap();
        assert_eq!(point_marker.bounds.size(),egui::Vec2::splat(30.));
        assert!(point_marker.direction.is_none());
        assert!(dir_marker.direction.unwrap().x < -0.999 && dir_marker.direction.unwrap().y.abs()<1e-5);
        assert!(dir_marker.bounds.width()>point_marker.bounds.width());
        let doubled=light_marker(l(&directional),time,|p|Some(egui::pos2(2.*p[0] as f32,2.*p[1] as f32))).unwrap();
        assert_eq!(doubled.bounds.size(),dir_marker.bounds.size());
        let mut end_on=l(&directional).clone();
        end_on.object_transform.as_mut().unwrap().rotation=[0.;3];
        assert!(light_marker(&end_on,time,project).unwrap().direction.is_none());

        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.session=Session::new(doc.clone()).unwrap();
        s.authoring.views.enabled=true;
        s.authoring.views.full_view=Some(1);
        s.set_gizmo_mode(0);
        s.deselect_layers();
        let before=s.session.snapshot();
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,700.))),
                events,..Default::default()
            },|root|egui::CentralPanel::default().show(root,|ui|s.four_views(ui,&ctx,&doc)).inner);
            out.textures_delta.clear();
            out.shapes
        };
        draw(&mut s,vec![]);
        let painted=draw(&mut s,vec![]);
        // Actual orthographic painter emits a circular point source and
        // multiple directional arrow/diamond line segments in the light tint.
        let tint=Color32::from_rgb(235,195,111);
        assert!(painted.iter().any(|shape|matches!(&shape.shape,egui::Shape::Circle(c) if c.stroke.color==tint)));
        assert!(painted.iter().filter(|shape|matches!(&shape.shape,egui::Shape::LineSegment{stroke,..} if stroke.color==tint)).count()>=15);
        let bounds=|id:&str|ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("light-marker",1usize,id)))).unwrap();
        for (id,pick) in [(&point,bounds(&point).center()+egui::vec2(-11.,0.)),
            (&directional,egui::pos2(bounds(&directional).left()+5.,bounds(&directional).center().y))]{
            let button=|pressed|egui::Event::PointerButton{pos:pick,button:egui::PointerButton::Primary,
                pressed,modifiers:Default::default()};
            draw(&mut s,vec![egui::Event::PointerMoved(pick),button(true)]);
            let selected=draw(&mut s,vec![button(false)]);
            assert_eq!(&s.selected,id);
            assert!(selected.iter().any(|shape|matches!(&shape.shape,egui::Shape::LineSegment{stroke,..} if stroke.color==Color32::LIGHT_BLUE)));
            // Selection and decoration do not author transformations or
            // create undo entries.
            assert!(s.session.current(&before));
            s.deselect_layers();
        }
    }

    #[test]
    fn four_view_solo_bounds_match_hidden_artwork() {
        let mut doc=editor::blank();
        {let c=doc.composition_mut();c.width=640;c.height=480;c.layers.clear();c.layer_order.clear();}
        let (doc,left)=aetherflow_headless::primitives::add(&doc,"cube").unwrap();
        let (mut doc,right)=aetherflow_headless::primitives::add(&doc,"cube").unwrap();
        for (id,x) in [(&left,180.),(&right,460.)] {
            let t=doc.composition_mut().layers.iter_mut().find(|l|&l.id==id).unwrap().object_transform.as_mut().unwrap();
            t.position=[x,240.,0.];t.scale=[0.3;3];
        }
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.session=Session::new(doc.clone()).unwrap();
        s.authoring.views.enabled=true;s.authoring.views.full_view=Some(1);s.deselect_layers();
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,doc:&Document|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,720.))),..Default::default()},
                |root|egui::CentralPanel::default().show(root,|ui|s.four_views(ui,&ctx,doc)).inner);
            out.textures_delta.clear();
            out.shapes.into_iter().filter_map(|s|match s.shape {
                egui::Shape::LineSegment{points,stroke} if stroke.color==Color32::from_gray(120)=>Some(points),
                _=>None
            }).collect::<Vec<_>>()
        };
        let _=draw(&mut s,&doc);
        let both=draw(&mut s,&doc);
        let mut solo=doc.clone();solo.composition_mut().layers.iter_mut().find(|l|l.id==left).unwrap().solo=true;
        let mut hidden=doc.clone();hidden.composition_mut().layers.iter_mut().find(|l|l.id==right).unwrap().visible=false;
        let one=draw(&mut s,&solo);
        assert!(!one.is_empty() && one.len()<both.len());
        assert_eq!(one,draw(&mut s,&hidden));
        assert_eq!(both,draw(&mut s,&doc));
    }

    #[test]
    fn four_views_keep_four_titles_and_camera_aov() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let (d, _) = aetherflow_headless::scene3d::add_camera(&editor::demo()).unwrap();
        s.session = Session::new(d.clone()).unwrap();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 700.),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| s.four_views(ui, &ctx, &d));
            },
        );
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    Some(t.galley.text().to_owned())
                } else {
                    None
                }
            })
            .collect();
        out.textures_delta.clear();
        assert!(labels.iter().any(|t| t == "Active Camera"));
        assert_eq!(
            labels.iter().filter(|t| t.contains("orthographic")).count(),
            3
        );
        assert_eq!(labels.iter().filter(|t| t.contains("AOV")).count(), 3);
    }
    #[test]
    fn four_view_paints_native_gpu_texture_and_rejects_stale_identity() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let (d, _) = aetherflow_headless::scene3d::add_camera(&editor::demo()).unwrap();
        s.session = Session::new(d.clone()).unwrap();
        s.authoring.views.enabled = true;
        let key=(s.session.session_id(),s.session.revision(),0);
        s.shown=Some(key);
        s.preview_composition=Some(d.composition().id.clone());
        let frame=aetherflow_headless::render::at_time_gpu_cancelable(&d,Time::new(0,1).unwrap(),&||false).unwrap();
        let output=Arc::new(aetherflow_headless::gpu_display::prepare(&frame,None,&||false).unwrap());
        let id=egui::TextureId::User(12345);
        s.native_preview=Some(NativePreviewTexture{id,output});
        s.native_preview_key=Some(key);
        let ctx=egui::Context::default();
        let paint=|s:&mut Studio| {
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,700.))),..Default::default()},|root|{
                egui::CentralPanel::default().show(root,|ui|s.four_views(ui,&ctx,&d));
            });
            out.textures_delta.clear();
            out.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Mesh(mesh) if mesh.texture_id==id))
        };
        assert!(s.texture.is_none());
        assert!(paint(&mut s),"native GPU preview must be painted in the active camera pane");
        s.native_preview_key=Some((key.0,key.1+1,key.2));
        assert!(!paint(&mut s),"a stale GPU preview id must not be presented");
    }
    #[test]
    fn actual_four_view_text_and_light_move_gestures() {
        exercise_light_move(aetherflow_headless::scene_lights::Kind::Point);
    }
    #[test]
    fn actual_four_view_spotlight_move_gestures() {
        exercise_light_move(aetherflow_headless::scene_lights::Kind::Spot);
    }
    fn exercise_light_move(kind: aetherflow_headless::scene_lights::Kind) {
        let doc = if let Ok(path) = std::env::var("AFS_3D_MANIPULATOR_FIXTURE") {
            aetherflow_headless::storage::open(std::path::Path::new(&path)).unwrap()
        } else {
            let mut doc = editor::blank();
            doc.assets.push(aetherflow_headless::document::ProjectItem {
                id: "gizmo-text".into(),
                name: "O".into(),
                kind: "text".into(),
                size: [100., 100.],
                color_linear: [1.; 4],
                path: Some(format!(
                    "{}/examples/text3d/counter.svg",
                    env!("CARGO_MANIFEST_DIR")
                )),
                primitive: None,
                path_geometry: None,
                shape: None,
                duration: None,
            });
            for f in ["project-items.v1", "media-sources.v1", "live-text.v1"] {
                editor::feature(&mut doc, f);
            }
            doc.extensions.insert(aetherflow_headless::text::EXT.into(),serde_json::json!({"gizmo-text":aetherflow_headless::text::TextSource {content:"O".into(),..Default::default()}}));
            let (id, Command::ReplaceDocument { document }) =
                editor::instance(&doc, "gizmo-text").unwrap()
            else {
                panic!()
            };
            doc =
                aetherflow_headless::text3d::set(&document, &id, Some(Default::default())).unwrap();
            doc.composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == id)
                .unwrap()
                .object_transform
                .as_mut()
                .unwrap()
                .position = [260., 120., 0.];
            doc = aetherflow_headless::scene3d::add_camera(&doc).unwrap().0;
            doc = aetherflow_headless::scene_lights::create(
                &doc,
                kind,
            )
            .unwrap()
            .0;
            doc
        };
        for id in doc
            .composition()
            .layers
            .iter()
            .filter(|l| l.extrusion.is_some() || l.light.is_some())
            .map(|l| l.id.clone())
        {
            let (tx, _) = mpsc::sync_channel(1);
            let (_, rx) = mpsc::sync_channel(1);
            let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
            s.session = Session::new(doc.clone()).unwrap();
            s.authoring.views.enabled = true;
            // A normal 2D path/layer selection must preserve point editing.
            let ordinary = doc
                .composition()
                .layers
                .iter()
                .find(|l| !l.scene_3d)
                .unwrap()
                .id
                .clone();
            s.alpha.tool = alpha::Tool::Points;
            s.select_layer(&ordinary);
            assert!(s.alpha.tool == alpha::Tool::Points);
            s.select_with_modifiers(&ordinary, egui::Modifiers::NONE);
            assert!(s.alpha.tool == alpha::Tool::Points);
            // Selecting the camera itself must also exit path editing.
            let camera = doc
                .composition()
                .layers
                .iter()
                .find(|l| l.camera.is_some())
                .unwrap()
                .id
                .clone();
            s.select_layer(&camera);
            assert!(
                s.alpha.tool == alpha::Tool::Select,
                "camera selection must restore object selection"
            );
            s.alpha.tool = alpha::Tool::Pen;
            s.select_with_modifiers(&id, egui::Modifiers::NONE);
            assert!(
                s.alpha.tool == alpha::Tool::Select,
                "selecting a 3D layer must leave pen mode"
            );
            s.alpha.tool = alpha::Tool::Points;
            s.select_layer(&id);
            assert!(
                s.alpha.tool == alpha::Tool::Select,
                "selecting a 3D layer must leave point editing"
            );
            s.set_gizmo_mode(0);
            let ctx = egui::Context::default();
            let run = |s: &mut Studio, events| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1100., 700.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |root| {
                        egui::CentralPanel::default().show(root, |ui| {
                            let d = s.session.snapshot().document;
                            s.four_views(ui, &ctx, &d);
                        });
                    },
                );
                out.textures_delta.clear();
            };
            run(&mut s, vec![]);
            run(&mut s, vec![]);
            let c = doc.composition();
            let content = s.authoring.views.navigation[1].viewport.unwrap().0;
            let focal = c
                .layers
                .iter()
                .find_map(|l| l.camera.as_ref().map(|c| c.zoom))
                .unwrap_or(c.width.max(c.height) as f64 * 1.5);
            let scale = (content.width() / ((c.width.max(c.height) as f64 + focal) * 1.25) as f32)
                .min(content.height() / ((c.width.max(c.height) as f64 + focal) * 1.25) as f32);
            let pivot = aetherflow_headless::scene3d::selection_geometry(
                &doc,
                &s.layer().unwrap(),
                s.time(),
            )
            .unwrap()
            .2;
            let center = content.center()
                + egui::vec2(
                    (pivot[0] - c.width as f64 / 2.) as f32,
                    (pivot[1] - c.height as f64 / 2.) as f32,
                ) * scale;

            // With a hidden gizmo, a direct geometry click must still select
            // the 3D object and restore the main arrow (including reselect).
            let side_content = s.authoring.views.navigation[2].viewport.unwrap().0;
            let side_scale = (side_content.width()
                / ((c.width.max(c.height) as f64 + focal) * 1.25) as f32)
                .min(
                    side_content.height() / ((c.width.max(c.height) as f64 + focal) * 1.25) as f32,
                );
            let vertices = aetherflow_headless::scene3d::selection_geometry(
                &doc,
                &s.layer().unwrap(),
                s.time(),
            )
            .unwrap()
            .0;
            let bounds = vertices.into_iter().fold(Rect::NOTHING, |r, p| {
                r.union(Rect::from_center_size(
                    side_content.center()
                        + egui::vec2(
                            (p[2] - focal / 2.) as f32,
                            (p[1] - c.height as f64 / 2.) as f32,
                        ) * side_scale,
                    egui::Vec2::splat(1.),
                ))
            });
            let pick = bounds.center();
            s.alpha.tool = alpha::Tool::Pen;
            let pick_event = |pressed| egui::Event::PointerButton {
                pos: pick,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            run(
                &mut s,
                vec![egui::Event::PointerMoved(pick), pick_event(true)],
            );
            run(&mut s, vec![pick_event(false)]);
            assert!(
                s.alpha.tool == alpha::Tool::Select,
                "hidden gizmo must not mask an object pick"
            );
            assert_eq!(
                s.selected, id,
                "viewport pick must retain the intended object"
            );

            let start = center + egui::vec2(48., 0.);
            let end = start + egui::vec2(25., 0.);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let before = s.session.snapshot();
            run(
                &mut s,
                vec![egui::Event::PointerMoved(start), button(start, true)],
            );
            assert!(
                s.gizmo_active(),
                "{id}: press on the actual front-view X axis did not capture drag; selected {}",
                s.selected
            );
            run(&mut s, vec![egui::Event::PointerMoved(end)]);
            run(&mut s, vec![button(end, false)]);
            let after = s.session.snapshot();
            let prior = before
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .object_transform
                .as_ref()
                .unwrap();
            let next = after
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .object_transform
                .as_ref()
                .unwrap();
            assert!(
                next.position[0] > prior.position[0],
                "{id}: actual front-view X axis drag did not move layer"
            );
            assert_eq!(next.position[1..], prior.position[1..]);
            assert_eq!(after.revision, before.revision + 1);
            // The active-camera pane renders through the native texture path.
            s.history(false);
            s.select_layer(&id);
            s.alpha.tool = alpha::Tool::Hand;
            s.set_gizmo_mode(0);
            assert!(s.alpha.tool == alpha::Tool::Select);
            let reset = s.session.snapshot();
            s.shown = Some((reset.session_id, reset.revision, s.frame));
            s.preview_composition = Some(reset.document.composition().id.clone());
            let frame = aetherflow_headless::render::at_time_gpu_cancelable(
                &reset.document,
                s.time(),
                &|| false,
            )
            .unwrap();
            let output = Arc::new(
                aetherflow_headless::gpu_display::prepare(&frame, None, &|| false).unwrap(),
            );
            s.native_preview = Some(NativePreviewTexture {
                id: egui::TextureId::User(12346),
                output,
            });
            s.native_preview_key = s.shown;
            run(&mut s, vec![]);
            run(&mut s, vec![]);
            let content = s.authoring.views.navigation[0].viewport.unwrap().0;
            let scale = (content.width() / c.width as f32).min(content.height() / c.height as f32);
            let r = Rect::from_center_size(
                content.center(),
                egui::vec2(c.width as f32, c.height as f32) * scale,
            );
            let l = s.layer().unwrap();
            let pivot =
                aetherflow_headless::scene3d::selection_geometry(&reset.document, &l, s.time())
                    .unwrap()
                    .2;
            let p = aetherflow_headless::scene3d::project_point(&reset.document, pivot, s.time())
                .unwrap()
                .unwrap();
            let q = aetherflow_headless::scene3d::project_point(
                &reset.document,
                [pivot[0] + 16., pivot[1], pivot[2]],
                s.time(),
            )
            .unwrap()
            .unwrap();
            let center = r.min + egui::vec2(p[0] as f32, p[1] as f32) * scale;
            let dir = egui::vec2((q[0] - p[0]) as f32, (q[1] - p[1]) as f32).normalized();
            // Find a camera-view click point where this object is topmost,
            // rather than accidentally clicking the overlapping light/camera.
            let camera_doc = &reset.document;
            let points = aetherflow_headless::scene3d::selection_geometry(camera_doc, &l, s.time())
                .unwrap()
                .0
                .into_iter()
                .filter_map(|v| {
                    aetherflow_headless::scene3d::project_point(camera_doc, v, s.time()).unwrap()
                })
                .collect::<Vec<_>>();
            let bounds = points
                .into_iter()
                .map(|p| egui::pos2(p[0] as f32, p[1] as f32))
                .fold(Rect::NOTHING, |bounds, p| {
                    bounds.union(Rect::from_center_size(p, egui::Vec2::ZERO))
                });
            let pick = (1..10)
                .flat_map(|y| {
                    (1..10).map(move |x| {
                        egui::pos2(
                            bounds.left() + bounds.width() * x as f32 / 10.,
                            bounds.top() + bounds.height() * y as f32 / 10.,
                        )
                    })
                })
                .find(|p| {
                    content.contains(r.min + p.to_vec2() * scale)
                        && camera_doc
                            .composition()
                            .layer_order
                            .iter()
                            .rev()
                            .filter_map(|id| {
                                camera_doc
                                    .composition()
                                    .layers
                                    .iter()
                                    .find(|layer| &layer.id == id)
                            })
                            .find(|layer| {
                                layer.scene_3d
                                    && evaluate::layer_enabled(layer, s.time())
                                    && s.hit_layer(camera_doc, layer, [p.x as f64, p.y as f64])
                            })
                            .is_some_and(|layer| layer.id == id)
                })
                .expect("visible unobstructed camera-view pick point");
            let pick = r.min + pick.to_vec2() * scale;
            s.alpha.tool = alpha::Tool::Points;
            run(
                &mut s,
                vec![egui::Event::PointerMoved(pick), button(pick, true)],
            );
            run(&mut s, vec![button(pick, false)]);
            assert!(
                s.alpha.tool == alpha::Tool::Select,
                "camera-view pick must restore the selection arrow"
            );
            assert_eq!(
                s.selected, id,
                "camera-view click must retain intended object"
            );
            let start = center + dir * 48.;
            let end = start + dir * 25.;
            run(
                &mut s,
                vec![egui::Event::PointerMoved(start), button(start, true)],
            );
            assert!(
                s.gizmo_active(),
                "{id}: active camera axis did not capture drag; selected {}",
                s.selected
            );
            run(&mut s, vec![egui::Event::PointerMoved(end)]);
            run(&mut s, vec![button(end, false)]);
            let after = s.session.snapshot();
            let next = after
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .object_transform
                .as_ref()
                .unwrap();
            let prior = reset
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .object_transform
                .as_ref()
                .unwrap();
            assert!(
                next.position[0] > prior.position[0],
                "{id}: active camera axis drag did not move layer"
            );
            assert_eq!(after.revision, reset.revision + 1);
        }
    }
    #[test]
    fn camera_axis_drag_preserves_other_coordinates() {
        let (d, id) = aetherflow_headless::scene3d::add_camera(&editor::demo()).unwrap();
        let layer = d
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .clone();
        let base = layer.object_transform.clone().unwrap();
        let drag = Drag {
            layer,
            view: 2,
            start: egui::pos2(0., 0.),
            current: egui::pos2(50., 10.),
            scale: 0.5,
            rotate: false,
            axis: Some(2),
            mesh: false,
            session: 0,
            revision: 0,
        };
        let v = candidate(&drag, Time::new(0, 1).unwrap());
        assert_eq!(
            v.position,
            [base.position[0], base.position[1], base.position[2] + 100.]
        );
    }
}
