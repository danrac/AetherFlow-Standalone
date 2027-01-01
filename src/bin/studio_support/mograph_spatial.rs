use super::*;
use aetherflow_headless::{
    curve3d::{self as cv, Point},
    mograph::{self, Node},
    mograph3d as spatial, parenting3d as mat,
};

/// Explicit preset replacement, shared with the Modeling guide node.
pub(super) fn curve_shape_controls(ui:&mut egui::Ui,curve:&mut cv::Curve)->bool{
    let old=cv::CurvePreset::identify(curve);let mut chosen=None;
    icons::property_row(ui,"Curve shape",|ui|{
        let combo=egui::ComboBox::from_id_salt("native-curve-shape-preset").selected_text(old.map_or("Custom",|p|p.label())).show_ui(ui,|ui|{
            for preset in cv::CurvePreset::ALL{
                if ui.selectable_label(old==Some(preset),preset.label()).on_hover_text("Explicitly replace this shared curve's control points and keys; Undo restores them.").clicked(){chosen=Some(preset);}
            }
        });
        #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new("curve-shape-combo-test"),combo.response.rect));
        #[cfg(not(test))] let _=combo;
    });
    let mut changed=false;
    if let Some(preset)=chosen.filter(|p|Some(*p)!=old){*curve=preset.curve();changed=true;}
    // Editing the count alone does not replace an authored custom contour.
    // Regenerate is the explicit transaction that replaces points and keys.
    if cv::CurvePreset::identify(curve)==Some(cv::CurvePreset::Circle){
        let key=ui.id().with("circle-count-draft");
        let mut count=ui.data_mut(|d|d.get_temp::<usize>(key)).unwrap_or(curve.knots.len());
        ui.horizontal(|ui|{
            ui.label("Control points");
            let field=ui.add(egui::DragValue::new(&mut count).range(3..=64));
            #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new("circle-count-field-test"),field.rect));
            #[cfg(not(test))] let _=field;
            if ui.add_enabled(count!=curve.knots.len(),egui::Button::new("Regenerate Circle")).clicked(){
                if let Ok(next)=cv::CurvePreset::circle(count){*curve=next;changed=true;}
            }
        });
        ui.data_mut(|d|d.insert_temp(key,count));
    }else{
        ui.data_mut(|d|d.remove::<usize>(ui.id().with("circle-count-draft")));
    }
    changed|=ui.add_enabled(curve.knots.len()>=3,egui::Checkbox::new(&mut curve.closed,"Closed")).on_disabled_hover_text("Closed curves need at least three anchors.").changed();
    changed
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum PointMode{#[default] Move,Rotate,Scale}
#[derive(Clone,Debug)]
enum PointTarget{Marquee,MoveFree{pivot:Point},Tangent{id:u32,j:usize,pivot:Point},
    Axis{mode:PointMode,axis:usize,pivot:Point,screen:egui::Vec2,unit:f64}}
#[derive(Clone)]
struct CurvePointDrag{revision:u64,time:Time,view:u8,start:egui::Pos2,current:egui::Pos2,
    target:PointTarget,toggle:Option<u32>,single:Option<u32>,selected:Vec<u32>,draft:cv::Curve,moved:bool}
#[derive(Clone,Default)]
pub(super) struct CurvePointSelection{scope:Option<(u64,String,String)>,selected:Vec<u32>,mode:PointMode,drag:Option<CurvePointDrag>}
impl CurvePointSelection{
    pub(super) fn active(&self)->bool{self.drag.is_some()}
    pub(super) fn cancel(&mut self){self.drag=None;}
    pub(super) fn scope_layer(&mut self,layer:&str){if self.scope.as_ref().is_some_and(|(_,id,_)|id!=layer){*self=Self::default();}}
}
struct PointHandle{pos:egui::Pos2,color:Color32,target:PointTarget}
fn curve_screen_points(curve:&cv::Curve,time:Time,screen:&dyn Fn(Point)->Option<egui::Pos2>)->Vec<(u32,usize,Point,egui::Pos2)>{
    let mut result=vec![];
    for k in &curve.knots{if let Ok([a,b,c])=k.points(time){
        for (j,local) in [a,cv::add(a,b),cv::add(a,c)].into_iter().enumerate(){
            if let Some(p)=screen(local){result.push((k.id,j,local,p));}
        }
    }}
    result
}
fn curve_pivot(curve:&cv::Curve,time:Time,selected:&[u32])->Option<Point>{
    let mut p=[0.;3];let mut n=0.;
    for k in &curve.knots{if selected.contains(&k.id){if let Ok([a,_,_])=k.points(time){p=cv::add(p,a);n+=1.;}}}
    (n>0.).then(||p.map(|v|v/n))
}
fn curve_axes(p:Point,screen:&dyn Fn(Point)->Option<egui::Pos2>)->Option<[egui::Vec2;3]>{
    let center=screen(p)?;
    Some(std::array::from_fn(|axis|{let mut q=p;q[axis]+=0.1;screen(q).map(|q|(q-center)*10.).unwrap_or_default()}))
}
fn curve_group_handles(p:Point,mode:PointMode,screen:&dyn Fn(Point)->Option<egui::Pos2>)->Vec<PointHandle>{
    let Some(center)=screen(p)else{return vec![]};let Some(axes)=curve_axes(p,screen)else{return vec![]};
    let mut result=vec![];
    for axis in 0..3{
        let color=[Color32::LIGHT_RED,Color32::LIGHT_GREEN,Color32::LIGHT_BLUE][axis];
        let (direction,unit,pos)=if mode==PointMode::Rotate{
            // Choose a projected radial direction in the rotation plane and
            // derive its screen tangent from the other local basis axis.
            let a=(axis+1)%3;let b=(axis+2)%3;
            let (radial,tangent)=if axes[a].length_sq()>=axes[b].length_sq(){(axes[a],axes[b])}else{(axes[b],-axes[a])};
            if radial.length()<0.001{continue;}
            let pos=center+radial.normalized()*[47.,57.,67.][axis];
            let direction=if tangent.length()<0.001{egui::vec2(-radial.y,radial.x).normalized()}else{tangent.normalized()};
            (direction,1./50.,pos)
        }else{
            let mut length=axes[axis].length();
            let direction=if length<0.001{length=axes.iter().map(|v|v.length()).fold(0.,f32::max);if length<0.001{continue;}egui::vec2(-0.707,-0.707)}else{axes[axis]/length};
            let distance=if mode==PointMode::Move{43.}else{59.};
            (direction,if mode==PointMode::Move{1./length as f64}else{1./59.},center+direction*distance)
        };
        result.push(PointHandle{pos,color,target:PointTarget::Axis{mode,axis,pivot:p,screen:direction,unit}});
    }
    result
}
fn curve_free_delta(p:Point,delta:egui::Vec2,depth:bool,screen:&dyn Fn(Point)->Option<egui::Pos2>)->Option<Point>{
    let axes=curve_axes(p,screen)?;
    let a=axes.iter().map(|v|v.x*v.x).sum::<f32>();let b=axes.iter().map(|v|v.y*v.y).sum::<f32>();
    let c=axes.iter().map(|v|v.x*v.y).sum::<f32>();let det=a*b-c*c;
    if det<=1e-12{return None;}
    if depth{return Some([0.,0.,if axes[2].length_sq()>0.001*a.max(b){delta.dot(axes[2])/axes[2].length_sq()}else{-delta.y/a.max(b).sqrt()}as f64]);}
    let q=egui::vec2((b*delta.x-c*delta.y)/det,(a*delta.y-c*delta.x)/det);
    Some(axes.map(|v|q.dot(v)as f64))
}
fn curve_drag_candidate(original:&cv::Curve,g:&CurvePointDrag,depth:bool,screen:&dyn Fn(Point)->Option<egui::Pos2>)->Option<cv::Curve>{
    let delta=g.current-g.start;
    let mut curve=original.clone();
    for k in &mut curve.knots{
        let before=k.points(g.time).ok()?;
        let mut after=before;
        match &g.target{
            PointTarget::Marquee=>return None,
            PointTarget::Tangent{id,j,pivot}=>{if k.id!=*id{continue;}after[*j]=cv::add(before[*j],curve_free_delta(*pivot,delta,depth,screen)?);}
            PointTarget::MoveFree{pivot}=>{if !g.selected.contains(&k.id){continue;}after[0]=cv::add(before[0],curve_free_delta(*pivot,delta,depth,screen)?);}
            PointTarget::Axis{mode,axis,pivot,screen,unit}=>{
                if !g.selected.contains(&k.id){continue;}
                let amount=delta.dot(*screen)as f64*unit;
                match mode{
                    PointMode::Move=>after[0][*axis]+=amount,
                    PointMode::Scale=>{let factor=(1.+amount).clamp(0.01,100.);after[0][*axis]=pivot[*axis]+(before[0][*axis]-pivot[*axis])*factor;for j in 1..3{after[j][*axis]*=factor;}}
                    PointMode::Rotate=>{let a=(*axis+1)%3;let b=(*axis+2)%3;let (sin,cos)=amount.sin_cos();
                        for j in 0..3{let origin=if j==0{*pivot}else{[0.;3]};let x=before[j][a]-origin[a];let y=before[j][b]-origin[b];after[j][a]=origin[a]+x*cos-y*sin;after[j][b]=origin[b]+x*sin+y*cos;}
                    }
                }
            }
        }
        for j in 0..3{for axis in 0..3{if (after[j][axis]-before[j][axis]).abs()>1e-7{k.edit(j*3+axis,after[j][axis],g.time,false).ok()?;}}}
    }
    Some(curve)
}
impl Studio {
    pub(super) fn selected_curve_guide_layer(&self)->Option<String>{
        let doc=self.session.document();if !doc.extensions.contains_key(cv::EXT){return None;}let node=self.authoring.nodes.workflows.selected.as_deref()?;
        let book=aetherflow_headless::workflows::read(doc).ok()?;
        let workflow=book.workflows.iter().find(|w|w.id==self.authoring.nodes.workflows.active)?;
        let guide=workflow.nodes.iter().find(|n|n.id==node&&n.kind=="curve_guide"&&!n.muted)?;
        let item=guide.item.as_deref()?;
        let layers:Vec<_>=doc.composition().layers.iter().filter(|l|l.source.as_deref()==Some(item)&&cv::get(doc,l).is_some()).collect();
        layers.iter().find(|l|l.id==self.selected).or_else(||(layers.len()==1).then(||&layers[0])).map(|l|l.id.clone())
    }
    pub(super) fn new_spatial_item(
        &mut self,
        result: aetherflow_headless::Result<(Document, String)>,
    ) {
        match result {
            Err(e) => self.status = e.to_string(),
            Ok((document, id)) => {
                self.apply(vec![Command::ReplaceDocument { document }]);
                if self
                    .session
                    .shared_document()
                    .composition()
                    .layers
                    .iter()
                    .any(|l| l.id == id)
                {
                    self.select_layer(&id);
                }
            }
        }
    }
    fn save_curve(&mut self, item: &str, curve: cv::Curve) {
        let mut document = self.session.snapshot().document;
        match cv::store(&mut document, item, curve) {
            Ok(()) => self.apply(vec![Command::ReplaceDocument { document }]),
            Err(e) => self.status = e.to_string(),
        }
    }
    pub(super) fn curve_editor(&mut self, ui: &mut egui::Ui, l: &Layer, mut curve: cv::Curve) {
        let Some(item) = l.source.as_deref() else {
            return;
        };
        let time = self.time();
        let mut changed = false;
        let mut remove = None;
        ui.label("3D Curve · shared item");
        ui.weak("Click anchors; Shift-click adds or toggles. Drag empty space to marquee. Move, Rotate or Scale selected anchors; drag handles independently. Shift-drag constrains depth.");
        changed |= ui.push_id(item,|ui|curve_shape_controls(ui,&mut curve)).inner;
        let count = curve.knots.len();
        egui::ScrollArea::vertical()
            .max_height(290.)
            .id_salt(("curve", item))
            .show(ui, |ui| {
                for (i, k) in curve.knots.iter_mut().enumerate() {
                    ui.push_id((item, k.id), |ui| {
                        egui::CollapsingHeader::new(format!("Point {}", k.id))
                            .default_open(i == 0)
                            .show(ui, |ui| {
                                let Ok(points) = k.points(time) else { return };
                                for (j, group) in ["Anchor", "In", "Out"].into_iter().enumerate() {
                                    ui.label(group);
                                    ui.horizontal_wrapped(|ui| {
                                        for axis in 0..3 {
                                            let idx = j * 3 + axis;
                                            let mut v = points[j][axis];
                                            let key = k.tracks.iter().position(|t| {
                                                t.property == cv::PARAMS[idx]
                                                    && t.keys
                                                        .iter()
                                                        .any(|a| a.time.compare(time).is_eq())
                                            });
                                            let toggle = ui
                                                .small_button(if key.is_some() {
                                                    "◆"
                                                } else {
                                                    "◇"
                                                })
                                                .on_hover_text("Toggle key at current time")
                                                .clicked();
                                            let edit = ui
                                                .add(
                                                    egui::DragValue::new(&mut v)
                                                        .prefix(["X ", "Y ", "Z "][axis])
                                                        .speed(0.5)
                                                        .range(-1e6..=1e6),
                                                )
                                                .changed();
                                            if let Some(track) = key.filter(|_| toggle) {
                                                k.tracks[track]
                                                    .keys
                                                    .retain(|a| !a.time.compare(time).is_eq());
                                                if k.tracks[track].keys.is_empty() {
                                                    k.tracks.remove(track);
                                                    let _ = k.edit(idx, v, time, false);
                                                }
                                                changed = true;
                                            } else if edit || toggle {
                                                changed |= k.edit(idx, v, time, toggle).is_ok();
                                            }
                                        }
                                    });
                                }
                                if count > if curve.closed { 3 } else { 2 } {
                                    if ui.small_button("Remove point").clicked() {
                                        remove = Some(i);
                                    }
                                }
                            });
                    });
                }
            });
        if let Some(i) = remove {
            curve.knots.remove(i);
            changed = true;
        }
        if count < 128 && ui.button("Append point").clicked() {
            let id = curve
                .knots
                .iter()
                .map(|k| k.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            let last = curve.knots.last().unwrap().anchor;
            curve
                .knots
                .push(cv::Knot::new(id, cv::add(last, [50., 0., 25.])));
            changed = true;
        }
        if changed {
            self.save_curve(item, curve)
        }
    }
    pub(super) fn spatial_curve_view(
        &mut self, ui: &mut egui::Ui, doc: &Document, l: &Layer, view: u8,
        clip: Rect, project: &dyn Fn(Point) -> Option<egui::Pos2>,
    ) -> Option<bool> {
        let original=cv::get(doc,l)?;
        let item=l.source.as_deref()?;
        let time=self.time();
        let Ok(world)=cv::world(doc,l,time) else{return Some(false)};
        let screen=|p|project(mat::point(world,p));
        let snapshot=self.session.snapshot();
        // Shared across the guide's viewports, never stored in the authored document.
        let scope=(snapshot.session_id,l.id.clone(),item.to_owned());
        let mut state=std::mem::take(&mut self.authoring.comp_gizmo.curve_points);
        if state.scope.as_ref()!=Some(&scope){state=CurvePointSelection{scope:Some(scope),..Default::default()};}
        state.selected.retain(|id|original.knots.iter().any(|k|k.id==*id));
        let escape=ui.input(|i|i.key_pressed(egui::Key::Escape)||!i.focused);
        if escape {state.drag=None;state.selected.clear();}
        if state.drag.as_ref().is_some_and(|g|g.revision!=snapshot.revision||g.time!=time){state.drag=None;}
        let toolbar=Rect::from_min_size(clip.min+egui::vec2(8.,8.),egui::vec2(252.,26.));
        let response=ui.interact(clip,ui.id().with(("curve-point-canvas",view,&l.id)),egui::Sense::click_and_drag());
        let mut mode=state.mode;
        ui.scope_builder(egui::UiBuilder::new().max_rect(toolbar),|ui|{
            ui.horizontal(|ui|{
                for (m,label) in [(PointMode::Move,"Move"),(PointMode::Rotate,"Rotate"),(PointMode::Scale,"Scale")]{
                    let r=ui.selectable_label(mode==m,label);if r.clicked(){mode=m;}
                    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("curve-point-mode-test",label)),r.rect));
                }
                ui.label(format!("{} selected",state.selected.len()));
            });
        });
        if state.drag.is_none(){state.mode=mode;}
        let hit_curve=state.drag.as_ref().map(|g|&g.draft).unwrap_or(&original);
        let points=curve_screen_points(hit_curve,time,&screen);
        let selected=state.selected.clone();
        let pivot=curve_pivot(hit_curve,time,&selected);
        let handles=pivot.map(|p|curve_group_handles(p,state.mode,&screen)).unwrap_or_default();
        let pointer=ui.input(|i|i.pointer.interact_pos());
        let pressed=ui.input(|i|i.pointer.button_pressed(egui::PointerButton::Primary));
        let released=ui.input(|i|i.pointer.button_released(egui::PointerButton::Primary));
        let down=ui.input(|i|i.pointer.primary_down());
        let shift=ui.input(|i|i.modifiers.shift);
        // Reserve the viewer's own point-edit gesture, rather than allowing a
        // marquee to simultaneously select/move a composition layer.
        let on_toolbar=pointer.is_some_and(|p|toolbar.contains(p));
        if !escape&&state.drag.is_none()&&pressed&&!on_toolbar {
            if let Some(p)=pointer.filter(|p|clip.contains(*p)){
                if ui.rect_contains_pointer(clip)||response.is_pointer_button_down_on(){
                    let nearest=points.iter().filter(|(_,_,_,q)|clip.contains(*q)&&q.distance(p)<=8.)
                        .min_by(|a,b|a.3.distance(p).total_cmp(&b.3.distance(p)));
                    let mut toggle=None;let mut single=None;
                    let target=if let Some((id,j,local,_))=nearest{
                        if *j==0{
                            if !shift{single=Some(*id);}
                            if state.selected.contains(id){if shift{toggle=Some(*id);}}
                            else{if !shift{state.selected.clear();}state.selected.push(*id);}
                            PointTarget::MoveFree{pivot:*local}
                        }else{PointTarget::Tangent{id:*id,j:*j,pivot:*local}}
                    }else if let Some(handle)=handles.iter().filter(|h|h.pos.distance(p)<=9.)
                        .min_by(|a,b|a.pos.distance(p).total_cmp(&b.pos.distance(p))){
                        handle.target.clone()
                    }else if let Some(pivot)=pivot.filter(|piv|state.mode==PointMode::Move&&screen(*piv).is_some_and(|q|q.distance(p)<=8.)){
                        PointTarget::MoveFree{pivot}
                    }else{
                        if !shift{state.selected.clear();}
                        PointTarget::Marquee
                    };
                    let drag=CurvePointDrag{revision:snapshot.revision,time,view,start:p,current:p,
                        target,toggle,single,selected:state.selected.clone(),draft:original.clone(),moved:false};
                    state.drag=Some(drag);
                }
            }
        }
        let had_drag=state.drag.as_ref().is_some_and(|g|g.view==view);
        let mut commit=None;
        if let Some(g)=state.drag.as_mut().filter(|g|g.view==view){
            if let Some(p)=pointer {g.current=p;}
            g.moved|=g.current.distance(g.start)>3.;
            if g.moved&&!matches!(g.target,PointTarget::Marquee){
                if let Some(candidate)=curve_drag_candidate(&original,g,shift,&screen){g.draft=candidate;}
            }
            if released{
                if matches!(g.target,PointTarget::Marquee){
                    if g.moved{
                        let rect=Rect::from_two_pos(g.start,g.current);
                        for (id,j,_,q) in &points{if *j==0&&rect.contains(*q)&&clip.contains(*q)&&!state.selected.contains(id){state.selected.push(*id);}}
                    }
                }else if !g.moved {
                    if let Some(id)=g.toggle{state.selected.retain(|x|*x!=id);}
                    else if let Some(id)=g.single{state.selected=vec![id];}
                }else if g.draft!=original{commit=Some(g.draft.clone());}
                state.drag=None;
            }else if !down{state.drag=None;}
        }
        // Paint the live draft only; native geometry is committed once on release.
        let shown=state.drag.as_ref().map(|g|&g.draft).or(commit.as_ref()).unwrap_or(&original);
        let painter=ui.painter().with_clip_rect(clip);
        let color=Color32::from_rgb(60,215,193);
        if let Ok(table)=shown.table(world,time){
            for pair in table.frames.windows(2){if let (Some(a),Some(b))=(project(pair[0].position),project(pair[1].position)){painter.line_segment([a,b],(1.6,color));}}
        }
        for k in &shown.knots{
            let Ok([anchor,incoming,outgoing])=k.points(time) else{continue};
            let Some(center)=screen(anchor) else{continue};
            let selected=state.selected.contains(&k.id);
            for (j,p) in [anchor,cv::add(anchor,incoming),cv::add(anchor,outgoing)].into_iter().enumerate(){
                let Some(pos)=screen(p).filter(|p|clip.contains(*p)) else{continue};
                if j>0{painter.line_segment([center,pos],(1.,color));}
                if selected&&j==0{painter.circle_stroke(pos,8.,(2.,Color32::WHITE));}
                painter.circle_filled(pos,if j==0{5.}else{3.5},if j==0{if selected{Color32::YELLOW}else{color}}else{Color32::WHITE});
            }
        }
        if let Some(p)=curve_pivot(shown,time,&state.selected){
            if let Some(center)=screen(p){
                painter.circle_stroke(center,5.,(1.5,Color32::WHITE));
                for h in curve_group_handles(p,state.mode,&screen){
                    painter.line_segment([center,h.pos],(1.5,h.color));
                    painter.rect_filled(Rect::from_center_size(h.pos,egui::vec2(9.,9.)),1.,h.color);
                    if let PointTarget::Axis{axis,..}=h.target{painter.text(h.pos+egui::vec2(8.,-8.),egui::Align2::LEFT_BOTTOM,["X","Y","Z"][axis],egui::FontId::proportional(10.),h.color);}
                }
            }
        }
        if let Some(g)=state.drag.as_ref().filter(|g|g.view==view&&matches!(g.target,PointTarget::Marquee)){
            let r=Rect::from_two_pos(g.start,g.current);
            painter.rect_filled(r,0.,Color32::from_rgba_unmultiplied(72,160,235,35));
            painter.rect_stroke(r,0.,(1.,Color32::LIGHT_BLUE),egui::StrokeKind::Inside);
        }
        let active=had_drag||state.drag.is_some()||commit.is_some()||on_toolbar||response.is_pointer_button_down_on()||response.clicked();
        self.authoring.comp_gizmo.curve_points=state;
        if let Some(draft)=commit{self.save_curve(item,draft);}
        Some(active)
    }
    pub(super) fn spatial_placement_view(
        &self,
        ui: &egui::Ui,
        doc: &Document,
        l: &Layer,
        clip: Rect,
        project: &dyn Fn(Point) -> Option<egui::Pos2>,
    ) {
        let Ok(batch) = spatial::plan(doc, &l.id, self.time(), mat::IDENTITY) else {
            return;
        };
        let painter = ui.painter().with_clip_rect(clip);
        for draw in batch.placements {
            let p = draw.rows.map(|r| r[3] as f64);
            let Some(a) = project(p) else { continue };
            for (j, col) in [
                Color32::LIGHT_RED,
                Color32::LIGHT_GREEN,
                Color32::LIGHT_BLUE,
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(b) = project(cv::add(p, draw.rows.map(|r| 12. * r[j] as f64))) {
                    painter.line_segment([a, b], (1.5, col));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aetherflow_headless::{
        modifiers::Modifier,
        mograph::{Field, Source},
    };
    #[test]
    fn field_cable_connect_and_undo_share_the_stack() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut document = editor::blank();
        let id = mograph::create(&mut document, Source::Layer("solid-blue".into())).unwrap();
        let l = document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap();
        let mut f = Modifier::new("field", "field-1".into());
        f.node = Some(Node::Field(Field::Linear));
        l.modifiers
            .extend([Modifier::new("transform", "move".into()), f]);
        s.apply(vec![Command::ReplaceDocument { document }]);
        s.select_layer(&id);
        assert!(s.open_mograph_controller(&id));
        let before = s.session.snapshot().document;
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut start = egui::Pos2::ZERO;
            let _ = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1050., 450.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let layer = s.layer().unwrap();
                    let area=ui.available_rect_before_wrap();start=area.min;
                    s.mograph_graph_canvas(ui,&layer,area);
                },
            );
            start
        };
        let origin = run(&mut s, vec![]);
        let from = origin + egui::vec2(420., 260.);
        let to = origin + egui::vec2(680., 102.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut s,
            vec![egui::Event::PointerMoved(from), button(from, true)],
        );
        run(
            &mut s,
            vec![egui::Event::PointerMoved(from + egui::vec2(15., 0.))],
        );
        run(&mut s, vec![egui::Event::PointerMoved(to)]);
        run(&mut s, vec![button(to, false)]);
        assert_eq!(
            s.layer().unwrap().modifiers[2].field_id.as_deref(),
            Some("field-1")
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(before, s.session.snapshot().document);
    }
    #[test]
    fn native_curve_selection_marquee_group_transform_one_undo() {
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let w=aetherflow_headless::workflows::new_workflow("selection-guide","Selection guide");
        let mut node=aetherflow_headless::workflows::new_node(&w,"curve_guide");
        let (mut doc,id)=cv::create_guide_node(&editor::blank(),&mut node).unwrap();
        let asset=node.item.unwrap();let mut original=cv::CurvePreset::Circle.curve();
        original.knots[0].anchor[0]+=21.;original.knots[2].anchor[1]+=16.;
        cv::store(&mut doc,&asset,original.clone()).unwrap();
        s.apply(vec![Command::ReplaceDocument{document:doc}]);s.select_layer(&id);s.alpha.tool=alpha::Tool::Select;
        let layer=s.layer().unwrap();let ctx=egui::Context::default();
        let clip=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1400.,1000.));
        let project=|p:Point|Some(egui::pos2(400.+p[0]as f32+0.3*p[2]as f32,400.+p[1]as f32-0.25*p[2]as f32));
        let run=|s:&mut Studio, mut events:Vec<egui::Event>,shift:bool|{
            let mut modifiers=egui::Modifiers::default();modifiers.shift=shift;
            events.insert(0,egui::Event::ModifiersChanged(modifiers));
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(clip),events,..Default::default()},|ui|{
                let doc=s.session.shared_document();s.projected_gizmo(ui,&ctx,&doc,egui::Pos2::ZERO,1.,clip,3,&project);
            });
        };
        let gesture=|s:&mut Studio,a:egui::Pos2,b:egui::Pos2,shift:bool|{
            let mut modifiers=egui::Modifiers::default();modifiers.shift=shift;
            let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers};
            run(s,vec![egui::Event::PointerMoved(a)],shift);run(s,vec![button(a,true)],shift);
            if a!=b{run(s,vec![egui::Event::PointerMoved(a+(b-a)*0.5)],shift);run(s,vec![egui::Event::PointerMoved(b)],shift);}
            run(s,vec![button(b,false)],shift);
        };
        let curve=|s:&Studio|cv::get(s.session.document(),&s.layer().unwrap()).unwrap();
        let screen=|s:&Studio,p:Point|project(mat::point(cv::world(s.session.document(),&s.layer().unwrap(),s.time()).unwrap(),p)).unwrap();
        let sel=|s:&Studio|s.authoring.comp_gizmo.curve_points.selected.clone();
        run(&mut s,vec![],false);
        let p0=screen(&s,original.knots[0].anchor);let p1=screen(&s,original.knots[1].anchor);
        let ids=original.knots.iter().map(|k|k.id).collect::<Vec<_>>();
        let revision=s.session.revision();
        gesture(&mut s,p0,p0,false);assert_eq!(sel(&s),vec![ids[0]]);
        gesture(&mut s,p1,p1,true);assert_eq!(sel(&s),vec![ids[0],ids[1]]);
        gesture(&mut s,p0,p0,true);assert_eq!(sel(&s),vec![ids[1]]);
        // Empty-space marquee encompasses the full native closed contour.
        let bounds=original.knots.iter().map(|k|screen(&s,k.anchor)).fold(Rect::NOTHING,|r,p|r.union(Rect::from_min_max(p,p))).expand(30.);
        assert!(clip.contains_rect(bounds),"{bounds:?} within {clip:?}");gesture(&mut s,bounds.min,bounds.max,false);
        assert_eq!(sel(&s).len(),4);assert_eq!(s.session.revision(),revision);
        // Shift toggles a single point out, then a two-event movement edits
        // only the remaining three anchors in one native transaction.
        gesture(&mut s,p0,p0,true);assert_eq!(sel(&s).len(),3);
        let before=curve(&s);let r=s.session.revision();
        gesture(&mut s,p1,p1+egui::vec2(26.,17.),false);
        let moved=curve(&s);assert_eq!(s.session.revision(),r+1);assert_eq!(moved.knots[0],before.knots[0]);
        for i in 1..4{assert_ne!(moved.knots[i].anchor,before.knots[i].anchor);assert_eq!(moved.knots[i].incoming,before.knots[i].incoming);assert_eq!(moved.knots[i].outgoing,before.knots[i].outgoing);}
        assert_eq!(s.layer().unwrap(),layer);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(curve(&s),before);
        run(&mut s,vec![],false);
        // Real mode buttons and actual projected axis handle pointer drags.
        for (label,mode,axis) in [("Move",PointMode::Move,0),("Rotate",PointMode::Rotate,2),("Scale",PointMode::Scale,0)]{
            let button=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("curve-point-mode-test",label)))).unwrap().center();
            gesture(&mut s,button,button,false);assert_eq!(s.authoring.comp_gizmo.curve_points.mode,mode);
            let before=curve(&s);let selected=sel(&s);let pivot=curve_pivot(&before,s.time(),&selected).unwrap();
            let world=cv::world(s.session.document(),&s.layer().unwrap(),s.time()).unwrap();
            let handles=curve_group_handles(pivot,mode,&|p|project(mat::point(world,p)));
            let handle=handles.iter().find(|h|matches!(h.target,PointTarget::Axis{axis:a,..} if a==axis)).unwrap();
            let PointTarget::Axis{screen:direction,..}=handle.target else{unreachable!()};
            let r=s.session.revision();gesture(&mut s,handle.pos,handle.pos+direction*25.,false);
            let after=curve(&s);assert_eq!(s.session.revision(),r+1);assert_eq!(after.knots[0],before.knots[0]);
            assert_ne!(after.knots[1].anchor,before.knots[1].anchor);
            if mode==PointMode::Move{assert_eq!(after.knots[1].incoming,before.knots[1].incoming);}else{assert_ne!(after.knots[1].incoming,before.knots[1].incoming);}
            let p=curve_pivot(&after,s.time(),&selected).unwrap();
            for i in 0..3{if mode==PointMode::Move&&i==axis{assert!((p[i]-pivot[i]).abs()>1.);}else{assert!((p[i]-pivot[i]).abs()<1e-6);}}
            assert_eq!(s.layer().unwrap(),layer);
            let reopened=Document::parse(&s.session.document().serialize().unwrap()).unwrap();
            assert_eq!(cv::get(&reopened,&layer).unwrap(),after);
            s.session.undo(s.session.revision()).unwrap();assert_eq!(curve(&s),before);
            run(&mut s,vec![],false);
        }
        assert!(curve(&s).closed);assert_eq!(curve(&s).knots.len(),4);
    }
    #[test]
    fn native_graph_circle_viewport_drags_xyz_tangent_preserves_custom_then_reopens() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut w=aetherflow_headless::workflows::new_workflow("guide-viewport","Guide viewport");
        let mut node=aetherflow_headless::workflows::new_node(&w,"curve_guide");
        let (mut document,id)=cv::create_guide_node(&editor::blank(),&mut node).unwrap();
        let node_id=node.id.clone();let asset=node.item.clone();cv::store(&mut document,asset.as_deref().unwrap(),cv::CurvePreset::Circle.curve()).unwrap();w.nodes.push(node);
        aetherflow_headless::workflows::store(&mut document,&aetherflow_headless::workflows::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        s.apply(vec![Command::ReplaceDocument { document }]);
        s.select_layer(&id);s.authoring.nodes.workflows.active=w.id;s.authoring.nodes.workflows.selected=Some(node_id);
        s.ux.prefs.smart_viewer_mode=super::super::ux::SmartViewerMode::Auto;s.ux.viewer_focus="Node Editor".into();
        assert_eq!(s.selected_curve_guide_layer(),Some(id.clone()));assert!(!s.smart_viewer_is_node());
        s.ux.prefs.smart_viewer_mode=super::super::ux::SmartViewerMode::NodeEditor;assert!(!s.smart_viewer_is_node());
        s.alpha.tool = alpha::Tool::Select;
        let ctx = egui::Context::default();
        let clip = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 700.));
        let run = |s: &mut Studio, mut events: Vec<egui::Event>, shift| {
            let mut modifiers = egui::Modifiers::default();
            modifiers.shift = shift;
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(clip),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.shared_document();
                    s.projected_gizmo(ui, &ctx, &doc, egui::Pos2::ZERO, 1., clip, 3, &|p| {
                        Some(egui::pos2(p[0] as f32, p[1] as f32))
                    });
                },
            )
        };
        let drag = |s: &mut Studio, pos: egui::Pos2, delta: egui::Vec2, shift: bool| {
            let mut modifiers = egui::Modifiers::default();
            modifiers.shift = shift;
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            };
            run(s, vec![egui::Event::PointerMoved(pos)], shift);
            run(s, vec![button(pos, true)], shift);
            run(s, vec![egui::Event::PointerMoved(pos + delta)], shift);
            run(s, vec![button(pos + delta, false)], shift);
        };
        let knot = |s: &Studio| {
            cv::get(&s.session.shared_document(), &s.layer().unwrap())
                .unwrap()
                .knots[0]
                .clone()
        };
        let point = |s: &Studio, handle: bool| {
            let k = knot(s);
            let world =
                cv::world(&s.session.shared_document(), &s.layer().unwrap(), s.time()).unwrap();
            let p = mat::point(
                world,
                if handle {
                    cv::add(k.anchor, k.outgoing)
                } else {
                    k.anchor
                },
            );
            egui::pos2(p[0] as f32, p[1] as f32)
        };
        let painted=run(&mut s, vec![], false);
        // Optional CPU-only visual capture of actual native egui paint geometry
        // (not a screenshot or substitute for native Metal rendering).
        if let Ok(path)=std::env::var("AF_CURVE_GIZMO_CAPTURE"){
            fn emit(shape:&egui::Shape,svg:&mut String){
                use std::fmt::Write;
                match shape{
                    egui::Shape::Vec(v)=>for s in v{emit(s,svg);},
                    egui::Shape::Circle(c)=>{let _=write!(svg,"<circle cx='{}' cy='{}' r='{}' fill='rgb({},{},{})'/>",c.center.x,c.center.y,c.radius,c.fill.r(),c.fill.g(),c.fill.b());},
                    egui::Shape::LineSegment{points,stroke}=>{let _=write!(svg,"<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='rgb({},{},{})' stroke-width='{}'/>",points[0].x,points[0].y,points[1].x,points[1].y,stroke.color.r(),stroke.color.g(),stroke.color.b(),stroke.width);},
                    egui::Shape::Path(p)=>{let points=p.points.iter().map(|p|format!("{},{}",p.x,p.y)).collect::<Vec<_>>().join(" ");let _=write!(svg,"<polyline points='{points}' fill='none' stroke='#3cd7c1'/>");},
                    _=>{}
                }
            }
            let mut svg="<svg xmlns='http://www.w3.org/2000/svg' width='900' height='700' viewBox='0 0 900 700'><rect width='900' height='700' fill='#1a1c22'/>".to_owned();
            for shape in &painted.shapes{emit(&shape.shape,&mut svg);}
            svg.push_str("</svg>");std::fs::write(path,svg).unwrap();
        }
        let start = knot(&s);
        let pos = point(&s, false);
        drag(&mut s, pos, egui::vec2(21., 13.), false);
        assert!((knot(&s).anchor[0] - start.anchor[0] - 21.).abs() < 0.1);
        assert!((knot(&s).anchor[1] - start.anchor[1] - 13.).abs() < 0.1);
        let moved = knot(&s);
        let pos = point(&s, false);
        drag(&mut s, pos, egui::vec2(0., -17.), true);
        assert!((knot(&s).anchor[2] - moved.anchor[2] - 17.).abs() < 0.1);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(knot(&s), moved);
        let pos = point(&s, true);
        drag(&mut s, pos, egui::vec2(15., 5.), false);
        let final_knot = knot(&s);
        assert_ne!(final_knot.outgoing, moved.outgoing);
        assert_eq!(final_knot.anchor, moved.anchor);
        let mut custom=cv::get(s.session.document(),&s.layer().unwrap()).unwrap();
        assert_eq!(cv::CurvePreset::identify(&custom),None,"viewer edits must remain Custom");
        let original_custom=custom.clone();
        let edit_ctx=egui::Context::default();
        let out=edit_ctx.run_ui(egui::RawInput::default(),|ui|assert!(!curve_shape_controls(ui,&mut custom)));
        fn has(shape:&egui::Shape,text:&str)->bool{match shape{egui::Shape::Text(t)=>t.galley.text().contains(text),egui::Shape::Vec(v)=>v.iter().any(|s|has(s,text)),_=>false}}
        assert!(out.shapes.iter().any(|s|has(&s.shape,"Custom")));
        assert!(!out.shapes.iter().any(|s|has(&s.shape,"Regenerate Circle")),"edited curves cannot change count by accidentally regenerating");
        assert_eq!(custom,original_custom);
        let doc = Document::parse(&s.session.shared_document().serialize().unwrap()).unwrap();
        assert_eq!(s.layer().unwrap().source,asset);
        assert_eq!(
            cv::get(&doc, &s.layer().unwrap()).unwrap().knots[0],
            final_knot
        );
        s.session.undo(s.session.revision()).unwrap();assert_eq!(knot(&s),moved);
        s.session.redo(s.session.revision()).unwrap();assert_eq!(knot(&s),final_knot);
    }
}
