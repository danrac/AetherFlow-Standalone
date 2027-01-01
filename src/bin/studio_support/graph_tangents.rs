use super::*;
use aetherflow_headless::document::Track;

use std::collections::{BTreeMap,BTreeSet};
#[derive(Debug,Clone,PartialEq,Eq,PartialOrd,Ord,Hash)]
pub(super) struct HandleId {pub key:key_selection::KeyId,pub incoming:bool}
#[derive(Clone)]
pub(super) struct GraphMarquee{
    origin:egui::Pos2,base_keys:BTreeSet<key_selection::KeyId>,base_handles:BTreeSet<HandleId>,
    additive:bool,subtract:bool,context:(u64,u64,String,key_selection::TrackTarget),moved:bool,
}
#[derive(Clone)]
pub struct Drag {
    layer: String, target:key_selection::TrackTarget, track:Track,index:usize,incoming:bool,
    session:u64,revision:u64,axis:usize,
    members:BTreeSet<HandleId>,tracks:BTreeMap<String,Track>,
    plot:Rect,bounds:[f64;2],start:f64,span:f64,fps:f64,
    origin:egui::Pos2,handle_center:egui::Pos2,
}
pub(super) fn handle_id(layer:&str,target:key_selection::TrackTarget,track:&Track,index:usize,incoming:bool)->HandleId{
    HandleId{key:key_selection::target_key_id(layer,target,&track.property,track.keys[index].time),incoming}
}
pub(super) fn handle_points(track:&Track,axis:usize,fps:f64,scale:f64,to_screen:&impl Fn(f64,f64)->egui::Pos2,
    layer:&str,target:key_selection::TrackTarget)->Vec<(HandleId,usize,egui::Pos2,egui::Pos2)>{
    let component=|v:&serde_json::Value|v.as_f64().or_else(||v.get(axis).and_then(|v|v.as_f64())).unwrap_or(0.)*scale;
    let mut out=vec![];
    for (i,k) in track.keys.iter().enumerate(){for incoming in [true,false]{
        if let Some((j,w))=editable_handle(track,i,incoming){
            let other=&track.keys[j];let f=k.time.seconds()*fps;let v=component(&k.value);
            out.push((handle_id(layer,target.clone(),track,i,incoming),i,to_screen(f,v),
                to_screen(f+(other.time.seconds()*fps-f)*w[0],v+(component(&other.value)-v)*w[1])));
        }
    }}
    out
}
pub(super) fn moved_handle_selection(handles:&BTreeSet<HandleId>,old:&BTreeSet<key_selection::KeyId>,new:&BTreeSet<key_selection::KeyId>)->BTreeSet<HandleId>{
    let mut map=BTreeMap::new();
    for k in old{
        let same=|x:&key_selection::KeyId|x.layer==k.layer&&x.target==k.target&&x.property==k.property;
        let time=|x:&key_selection::KeyId|Time::new(x.time_num,x.time_den).unwrap();
        let mut a=old.iter().filter(|x|same(x)).collect::<Vec<_>>();let mut b=new.iter().filter(|x|same(x)).collect::<Vec<_>>();
        a.sort_by(|x,y|time(x).compare(time(y)));b.sort_by(|x,y|time(x).compare(time(y)));
        for (x,y) in a.into_iter().zip(b){map.insert(x.clone(),y.clone());}
    }
    handles.iter().map(|h|HandleId{key:map.get(&h.key).cloned().unwrap_or_else(||h.key.clone()),incoming:h.incoming}).collect()
}
fn weight_delta_tracks(d:&Drag,delta:[f64;2],overshoot:bool)->BTreeMap<String,Track>{
    let mut tracks=d.tracks.clone();
    for id in &d.members {
        let Some(track)=tracks.get_mut(&id.key.property)else{continue;};
        let Some(index)=track.keys.iter().position(|k|k.time.num==id.key.time_num&&k.time.den==id.key.time_den)else{continue;};
        let Some((neighbor,old))=editable_handle(track,index,id.incoming)else{continue;};
        let signed=d.target==key_selection::TrackTarget::Layer&&aetherflow_headless::document::permits_value_overshoot(&track.property)&&overshoot;
        let nonflat=|a:&serde_json::Value,b:&serde_json::Value|a.as_f64().zip(b.as_f64()).is_some_and(|(x,y)|(x-y).abs()>1e-12)
            || a.as_array().zip(b.as_array()).is_some_and(|(x,y)|x.iter().zip(y).any(|(a,b)|a.as_f64().zip(b.as_f64()).is_some_and(|(a,b)|(a-b).abs()>1e-12)));
        let mut weight=[(old[0]+delta[0]).clamp(0.,1.),old[1]];
        if delta[1]!=0.&&nonflat(&track.keys[index].value,&track.keys[neighbor].value){
            weight[1]=(old[1]+delta[1]).clamp(if signed{-2.}else{0.},if signed{3.}else{1.});
        }
        if weight==old{continue;}
        let mut tangent=track.keys[index].tangents.unwrap_or_default();
        if id.incoming{tangent.incoming=weight;}else{tangent.outgoing=weight;}
        track.keys[index].tangents=Some(tangent);
    }
    tracks
}
/// Axis snapping is measured in the displayed graph's screen space, not
/// normalized weights (which have unrelated time/value scales). Preserve the
/// pointer's radial length so Shift changes angle, not the intended influence.
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
enum HandleAxis { Free, Horizontal, Vertical }
fn temporal_handle_position(pointer:egui::Pos2,key:egui::Pos2,shift:bool,value_span:bool)->(egui::Pos2,HandleAxis){
    if !shift{return (pointer,HandleAxis::Free);}
    let delta=pointer-key;
    // A flat-value segment cannot encode a vertical temporal control with
    // its existing normalized value-weight representation. Retain horizontal
    // influence in the supported direction instead of inventing new data.
    if !value_span{return (egui::pos2(pointer.x,key.y),HandleAxis::Horizontal);}
    let radius=delta.length();
    if delta.x.abs()>=delta.y.abs(){
        (key+egui::vec2(radius.copysign(delta.x),0.),HandleAxis::Horizontal)
    }else{
        (key+egui::vec2(0.,radius.copysign(delta.y)),HandleAxis::Vertical)
    }
}
/// One eligibility rule shared by active native handles and overlay hit-tests.
pub(super) fn editable_handle(track:&Track,index:usize,incoming:bool)->Option<(usize,[f64;2])>{
    if aetherflow_headless::channels::has_spatial(track){return None;}
    let neighbor=if incoming{index.checked_sub(1)?}else{(index+1<track.keys.len()).then_some(index+1)?};
    let key=&track.keys[index];let other=&track.keys[neighbor];
    use aetherflow_headless::{document::TemporalMode,evaluate::SegmentInterpolation};
    let tangent=key.tangents.unwrap_or_default();
    let explicit=if incoming{tangent.incoming_mode}else{tangent.outgoing_mode};
    let editable=explicit==Some(TemporalMode::Bezier)||(explicit.is_none()&&track.interpolation=="weighted");
    let segment=if incoming{aetherflow_headless::evaluate::segment_interpolation(&track.interpolation,other,key)}else{aetherflow_headless::evaluate::segment_interpolation(&track.interpolation,key,other)};
    if !editable||matches!(segment,Some(SegmentInterpolation::Hold)|None){return None;}
    Some((neighbor,if incoming{tangent.incoming}else{tangent.outgoing}))
}
impl Studio {
    pub(super) fn graph_handles_only(&self)->bool{
        self.authoring.graph&&self.ux.hover_panel=="Timeline"&&self.authoring.selected_keys.is_empty()&&!self.authoring.graph_handles.is_empty()
    }
    pub(super) fn cancel_graph_selection_gesture(&mut self){
        self.authoring.tangent_drag=None;self.authoring.graph_multi_drag=None;self.authoring.graph_drag=None;
        self.authoring.graph_marquee=None;self.authoring.graph_scrub=false;
    }
    pub(super) fn cancel_live_graph_gesture_from_escape(&mut self)->bool{
        if !self.authoring.graph||!(self.authoring.tangent_drag.is_some()||self.authoring.graph_multi_drag.is_some()||self.authoring.graph_drag.is_some()||self.authoring.graph_marquee.is_some()){return false;}
        if let Some(m)=self.authoring.graph_marquee.take(){
            self.authoring.selected_keys=m.base_keys;self.authoring.graph_handles=m.base_handles;
        }
        self.cancel_graph_selection_gesture();true
    }
    pub(super) fn deselect_graph_handles(&mut self){
        self.cancel_graph_selection_gesture();self.authoring.graph_handles.clear();
    }
    pub(super) fn refuse_handle_only_command(&mut self)->bool{
        if !self.graph_handles_only(){return false;}
        self.status="Tangent handles are selected; this command does not edit keyframes or layers.".into();true
    }
    pub(super) fn graph_handle_scope(&mut self,layer:&Layer,target:&key_selection::TrackTarget,tracks:&[Track]){
        let snap=self.session.snapshot();let context=(snap.session_id,snap.document.composition().id.clone(),layer.id.clone(),target.clone());
        let visible=tracks.iter().map(|t|t.property.clone()).collect::<BTreeSet<_>>();
        if self.authoring.graph_handle_context.as_ref()!=Some(&context)||self.authoring.graph_handle_revision!=Some(snap.revision){
            self.authoring.graph_handles.clear();self.cancel_graph_selection_gesture();
        }else if self.authoring.graph_handle_visible!=visible{self.cancel_graph_selection_gesture();}
        self.authoring.graph_handle_visible=visible;
        self.authoring.graph_handle_context=Some(context);
        self.authoring.graph_handle_revision=Some(snap.revision);
        self.authoring.graph_handles.retain(|id|id.key.layer==layer.id&&id.key.target==*target&&tracks.iter().find(|t|t.property==id.key.property)
            .and_then(|t|t.keys.iter().position(|k|k.time.num==id.key.time_num&&k.time.den==id.key.time_den).map(|i|(t,i)))
            .is_some_and(|(t,i)|editable_handle(t,i,id.incoming).is_some()));
    }
    pub(super) fn begin_group_tangent(&mut self,ui:&egui::Ui,layer:&Layer,track:&Track,index:usize,incoming:bool,axis:usize,visible:&[Track],plot:Rect,bounds:[f64;2],pos:egui::Pos2){
        let target=self.authoring.graph_target.clone();let id=handle_id(&layer.id,target.clone(),track,index,incoming);
        let mods=ui.input(|i|i.modifiers);
        if mods.shift||mods.command{
            if !self.authoring.graph_handles.remove(&id){self.authoring.graph_handles.insert(id.clone());}else{return;}
        }else if !self.authoring.graph_handles.contains(&id){
            self.authoring.graph_handles.clear();
            // A selected key group explicitly dragging one of its handles
            // edits that corresponding side only. Explicit handle selections
            // take precedence and may independently include either side.
            if self.authoring.selected_keys.contains(&id.key){
                for t in visible{for (i,k) in t.keys.iter().enumerate(){
                    let peer=handle_id(&layer.id,target.clone(),t,i,incoming);
                    if self.authoring.selected_keys.contains(&peer.key)&&editable_handle(t,i,incoming).is_some(){self.authoring.graph_handles.insert(peer);}
                }}
            }else{self.authoring.selected_keys.clear();}
            self.authoring.graph_handles.insert(id.clone());
        }
        if !self.authoring.graph_handles.contains(&id){return;}
        let snap=self.session.snapshot();let (start,span)=self.timeline_view(&snap.document);let fps=snap.document.composition().fps.seconds();
        let scale=graph_speed::display_scale(&track.property,matches!(&target,key_selection::TrackTarget::Effect(_)));
        let screen=|f:f64,v:f64|egui::pos2(plot.left()+plot.width()*((f-start)/span)as f32,plot.bottom()-plot.height()*((v-bounds[0])/(bounds[1]-bounds[0]))as f32);
        let center=handle_points(track,axis,fps,scale,&screen,&layer.id,target.clone()).into_iter().find(|(h,_,_,_)|h==&id).map(|(_,_,_,p)|p).unwrap_or(pos);
        self.authoring.tangent_drag=Some(Drag{layer:layer.id.clone(),target,track:track.clone(),index,incoming,
            session:snap.session_id,revision:snap.revision,axis,members:self.authoring.graph_handles.clone(),
            tracks:visible.iter().map(|t|(t.property.clone(),t.clone())).collect(),plot,bounds,start,span,fps,origin:pos,handle_center:center});
        self.authoring.graph_scrub=false;self.authoring.graph_drag=None;self.authoring.graph_multi_drag=None;self.playing=false;
    }
    pub(super) fn update_group_tangent(&mut self,ui:&egui::Ui,layer:&Layer,visible:&[Track])->(BTreeMap<String,Track>,bool){
        let snap=self.session.snapshot();
        let cancelled=ui.input(|i|i.key_pressed(egui::Key::Escape)||!i.focused);
        if cancelled||self.authoring.tangent_drag.as_ref().is_some_and(|d|d.session!=snap.session_id||d.revision!=snap.revision||d.layer!=layer.id||d.target!=self.authoring.graph_target||d.members.iter().any(|m|!visible.iter().any(|t|t.property==m.key.property))){
            self.authoring.tangent_drag=None;
        }
        let Some(d)=self.authoring.tangent_drag.clone()else{return (BTreeMap::new(),cancelled);};
        let mut candidate=d.tracks.clone();
        if let Some(pos)=ui.input(|i|i.pointer.interact_pos()){
            if pos.distance(d.origin)>0.5{
                let (neighbor,old)=editable_handle(&d.track,d.index,d.incoming).unwrap();
                let key=&d.track.keys[d.index];let other=&d.track.keys[neighbor];
                let scale=graph_speed::display_scale(&d.track.property,matches!(&d.target,key_selection::TrackTarget::Effect(_)));
                let comp=|v:&serde_json::Value|v.as_f64().or_else(||v.get(d.axis).and_then(|v|v.as_f64())).unwrap_or(0.)*scale;
                let dy=comp(&other.value)-comp(&key.value);
                let key_screen=egui::pos2(d.plot.left()+d.plot.width()*((key.time.seconds()*d.fps-d.start)/d.span)as f32,
                    d.plot.bottom()-d.plot.height()*((comp(&key.value)-d.bounds[0])/(d.bounds[1]-d.bounds[0]))as f32);
                let (pos,axis_constraint)=temporal_handle_position(d.handle_center+(pos-d.origin),key_screen,ui.input(|i|i.modifiers.shift),dy.abs()>1e-12);
                let frame=d.start+(pos.x-d.plot.left())as f64/d.plot.width()as f64*d.span;
                let val=d.bounds[0]+(d.plot.bottom()-pos.y)as f64/d.plot.height()as f64*(d.bounds[1]-d.bounds[0]);
                let mut w=[((frame-key.time.seconds()*d.fps)/((other.time.seconds()-key.time.seconds())*d.fps)).clamp(0.,1.),old[1]];
                if axis_constraint==HandleAxis::Vertical{w[0]=0.;}
                if dy.abs()>1e-12{
                    let signed=d.target==key_selection::TrackTarget::Layer&&aetherflow_headless::document::permits_value_overshoot(&d.track.property)&&self.authoring.graph_overshoot;
                    w[1]=((val-comp(&key.value))/dy).clamp(if signed{-2.}else{0.},if signed{3.}else{1.});
                    if axis_constraint==HandleAxis::Horizontal{w[1]=0.;}
                }
                candidate=weight_delta_tracks(&d,[w[0]-old[0],w[1]-old[1]],self.authoring.graph_overshoot);
            }
        }
        if ui.input(|i|i.pointer.primary_released()){
            self.authoring.tangent_drag=None;
            let changed=candidate.iter().filter(|(p,t)|d.tracks.get(*p)!=Some(*t)).map(|(_,t)|t.clone()).collect::<Vec<_>>();
            if !changed.is_empty(){
                let selection=self.authoring.selected_keys.clone();let handles=self.authoring.graph_handles.clone();
                match d.target{
                    key_selection::TrackTarget::Layer=>self.apply(changed.into_iter().map(|value|Command::Track{layer:d.layer.clone(),value}).collect()),
                    key_selection::TrackTarget::Effect(index)=>{
                        let mut doc=snap.document;
                        let result=(||->Result<(),String>{
                            let e=doc.composition_mut().layers.iter_mut().find(|l|l.id==d.layer).and_then(|l|l.effects.get_mut(index)).ok_or("Effect removed during tangent edit")?;
                            for t in changed{let old=e.animation.get_mut(&t.property).ok_or("Effect track removed")?;*old=t;}
                            aetherflow_headless::modifiers::finish_edit(&mut doc).map_err(|e|e.to_string())?;doc.validate().map_err(|e|e.to_string())?;Ok(())
                        })();
                        match result{Ok(())=>{self.apply(vec![Command::ReplaceDocument{document:doc}]);self.rebind_effect_key_revision();},Err(e)=>self.status=e}
                    }
                }
                self.authoring.selected_keys=selection;self.authoring.graph_handles=handles;
                self.authoring.graph_handle_revision=Some(self.session.revision());
            }
        }
        ui.ctx().request_repaint();(candidate,true)
    }
    pub(super) fn begin_graph_marquee(&mut self,ui:&egui::Ui,layer:&Layer,pos:egui::Pos2){
        if !self.flush_fields(){return;}
        let snap=self.session.snapshot();let mods=ui.input(|i|i.modifiers);
        self.authoring.graph_marquee=Some(GraphMarquee{origin:pos,base_keys:self.authoring.selected_keys.clone(),base_handles:self.authoring.graph_handles.clone(),additive:mods.shift||mods.command,subtract:mods.shift&&mods.ctrl,
            context:(snap.session_id,snap.revision,layer.id.clone(),self.authoring.graph_target.clone()),moved:false});
        self.authoring.graph_scrub=false;self.authoring.graph_drag=None;self.playing=false;
    }
    pub(super) fn update_graph_marquee(&mut self,ui:&egui::Ui,layer:&Layer,bounds:Rect,keys:&[(key_selection::KeyId,Rect)],handles:&[(HandleId,Rect)],time:[f64;2])->bool{
        let Some(mut m)=self.authoring.graph_marquee.clone()else{return false;};
        let snap=self.session.snapshot();
        if m.context!=(snap.session_id,snap.revision,layer.id.clone(),self.authoring.graph_target.clone()){
            self.authoring.graph_marquee=None;return true;
        }
        if ui.input(|i|i.key_pressed(egui::Key::Escape)||!i.focused){
            self.authoring.selected_keys=m.base_keys;self.authoring.graph_handles=m.base_handles;self.authoring.graph_marquee=None;return true;
        }
        if let Some(p)=ui.input(|i|i.pointer.interact_pos()){
            m.moved|=p.distance(m.origin)>3.;
            if m.moved{
                let rect=Rect::from_two_pos(m.origin,p).intersect(bounds).intersect(ui.clip_rect());
                let mut ks=if m.additive||m.subtract{m.base_keys.clone()}else{BTreeSet::new()};
                let mut hs=if m.additive||m.subtract{m.base_handles.clone()}else{BTreeSet::new()};
                for (id,r) in keys{if r.intersects(rect){if m.subtract{ks.remove(id);}else{ks.insert(id.clone());}}}
                for (id,r) in handles{if r.intersects(rect){if m.subtract{hs.remove(id);}else{hs.insert(id.clone());}}}
                self.authoring.selected_keys=ks;self.authoring.graph_handles=hs;
                self.authoring.key_context=Some((snap.session_id,snap.document.composition().id.clone()));
                ui.painter().with_clip_rect(bounds).rect(rect,0.,Color32::from_rgba_unmultiplied(140,120,215,35),egui::Stroke::new(1.,Color32::LIGHT_BLUE),egui::StrokeKind::Inside);
            }
            if ui.input(|i|i.pointer.primary_released()){
                if !m.moved&&!m.additive&&!m.subtract{
                    self.authoring.selected_keys.clear();self.authoring.graph_handles.clear();
                    let frames=editor::timeline_frames(&snap.document).unwrap_or(1).max(2);
                    self.frame=(time[0]+(p.x-bounds.left())as f64/bounds.width()as f64*time[1]).round().clamp(0.,(frames-1)as f64)as i64;
                }
                self.authoring.graph_marquee=None;return true;
            }
            self.authoring.graph_marquee=Some(m);ui.ctx().request_repaint();
        }
        true
    }

    pub(super) fn graph_controls(&mut self, ui: &mut egui::Ui, layer: &Layer) -> bool {
        // Value is now the only authored Graph view. Resolve any previous
        // in-memory Speed mode to Value without touching a project or key.
        if self.authoring.graph_speed {
            self.authoring.graph_speed = false;
            self.authoring.graph_value_range = None;
        }
        let target = self.authoring.graph_target.clone();
        let mut tracks: Vec<Track> = match target {
            key_selection::TrackTarget::Layer => {
                aetherflow_headless::modifiers::edit_layer(layer).tracks
            }
            key_selection::TrackTarget::Effect(index) => layer
                .effects
                .get(index)
                .map(|effect| effect.animation.values().cloned().collect())
                .unwrap_or_default(),
        };
        if target == key_selection::TrackTarget::Layer {
            tracks.retain(|track| {
                track.property != aetherflow_headless::text_animation::PROPERTY && aetherflow_headless::mask_animation::address(&track.property)
                    .is_none_or(|(_, leaf)| leaf != "path")
            });
        }
        if tracks.is_empty() {
            return false;
        }
        if !tracks
            .iter()
            .any(|t| t.property == self.authoring.graph_property)
        {
            self.authoring.graph_property = tracks[0].property.clone();
        }
        let mut fitted = false;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("graph_property")
                .selected_text(aetherflow_headless::mask_animation::property_label(
                    layer,
                    &self.authoring.graph_property,
                ))
                .width(95.)
                .show_ui(ui, |ui| {
                    for track in &tracks {
                        let label = aetherflow_headless::mask_animation::property_label(layer, &track.property);
                        if ui.selectable_value(&mut self.authoring.graph_property, track.property.clone(), label).changed() { self.authoring.graph_value_range = None; self.focus_graph_channel_row(&layer.id,&track.property); }
                    }
                });
            let track = tracks
                .iter()
                .find(|t| t.property == self.authoring.graph_property)
                .unwrap();
            ui.label("Value Graph");
            if target == key_selection::TrackTarget::Layer && aetherflow_headless::channels::names(&track.property).is_some() {
                let mut next = self.session.snapshot().document;
                let editable = next.composition_mut().layers.iter_mut().find(|l| l.id == layer.id);
                if let Some(editable) = editable {
                    let spatial = !aetherflow_headless::channels::can_split(editable, &track.property);
                    let split = ui.add_enabled(!spatial, egui::Button::new("Separate Dimensions"))
                        .on_hover_text("Split this combined X/Y curve into independently editable scalar tracks. Existing temporal keys and easing are preserved. Authored spatial Bezier paths cannot be separated.");
                    if split.clicked() {
                        let names = aetherflow_headless::channels::names(&track.property).unwrap();
                        let active = names[self.authoring.graph_axis.min(1)];
                        if let Err(error) = aetherflow_headless::channels::split(editable, &track.property) { self.status = error.to_string(); return; }
                        editor::feature(&mut next, "separate-dimensions.v1");
                        editor::feature(&mut next, "transform-2d.v1");
                        if next.validate().is_ok() {
                            self.apply(vec![Command::ReplaceDocument { document: next }]);
                            self.authoring.selected_keys.clear();
                            self.authoring.graph_property = active.into();
                            self.authoring.graph_axis = 0;
                            self.authoring.graph_compare = true;
                            self.authoring.graph_value_range = None;
                        }
                    }
                }
            }
            if aetherflow_headless::channels::has_spatial(track) {
                ui.label("Spatial path · edit geometric handles in the viewport");
            }
            if ui.checkbox(&mut self.authoring.graph_compare, "Compare Curves")
                .on_hover_text("Compare numeric curves on the same time ruler, each with its own value scale. Shift-click or drag a selection across the layer curves.").changed(){
                self.cancel_graph_selection_gesture();
            }
            if target == key_selection::TrackTarget::Layer && aetherflow_headless::document::permits_value_overshoot(&track.property) {
                if ui.checkbox(&mut self.authoring.graph_overshoot, "Allow Overshoot")
                    .on_hover_text("Allow signed value handles on scalar position and rotation only. Time stays monotonic; opacity and scale remain bounded.").changed() {
                    self.authoring.graph_value_range=None;
                }
            }
            ui.add_enabled_ui(!self.authoring.selected_keys.is_empty(), |ui| {
                ui.menu_button("Selected Keys", |ui| self.key_ease_menu(ui));
            });
            let fit_button=ui.button("Fit Selected Keys").on_hover_text("Fit the active graph track to its selected keys; without a selection, fit all keys.");
            #[cfg(test)]
            {
                self.authoring.graph_fit_button = Some(fit_button.rect);
            }
            if fit_button.clicked() {
                let snap = self.session.snapshot();
                let fps = snap.document.composition().fps.seconds();
                let multi=self.graph_channel_properties(layer,&target,&tracks);
                let fit_tracks:Vec<_>=if multi.len()>1 {tracks.iter().filter(|t|multi.contains(&t.property)).collect()}else{vec![track]};
                let selected:Vec<_>=fit_tracks.iter().flat_map(|t|t.keys.iter().filter(|k|self.authoring.selected_keys.contains(&key_selection::target_key_id(&layer.id,target.clone(),&t.property,k.time)))).collect();
                let keys:Vec<_>=if selected.is_empty(){fit_tracks.iter().flat_map(|t|t.keys.iter()).collect()}else{selected};
                if !keys.is_empty() {
                    fitted = true;
                    let mut t0=keys.iter().map(|k|k.time.seconds()*fps).fold(f64::INFINITY,f64::min);
                    let mut t1=keys.iter().map(|k|k.time.seconds()*fps).fold(f64::NEG_INFINITY,f64::max);
                    if (t1-t0).abs()<1e-9 { t0-=1.; t1+=1.; } else {let pad=(t1-t0)*0.12;t0-=pad;t1+=pad;}
                    let frame_count=editor::timeline_frames(&snap.document).unwrap_or(1).max(2) as f64;
                    self.time_view.context=Some((snap.session_id,snap.document.composition().id.clone()));
                    self.time_view.zoom=(frame_count/(t1-t0).max(1.)).clamp(1.,frame_count);
                    self.time_view.start=t0.clamp(0.,(frame_count-frame_count/self.time_view.zoom).max(0.));
                    let mut lo = f64::INFINITY;
                    let mut hi = f64::NEG_INFINITY;
                    if !self.authoring.graph_speed {
                        let active_keys:Vec<_>=track.keys.iter().filter(|key|self.authoring.selected_keys.contains(&key_selection::target_key_id(&layer.id,target.clone(),&track.property,key.time))).collect();
                        let active_keys:Vec<_>=if active_keys.is_empty(){track.keys.iter().collect()}else{active_keys};
                        for key in active_keys {
                            if let Some(value) = key.value.as_f64().or_else(|| {
                                key.value.get(self.authoring.graph_axis).and_then(|value| value.as_f64())
                            }) {
                                let scale = graph_speed::display_scale(&track.property, matches!(&target, key_selection::TrackTarget::Effect(_)));
                                lo = lo.min(value * scale);
                                hi = hi.max(value * scale);
                            }
                        }
                    }
                    self.authoring.graph_value_range = (lo.is_finite() && hi.is_finite()).then(|| {
                        let padding = ((hi - lo) * 0.15).max(0.1);
                        [lo - padding, hi + padding]
                    });
                }
            }
            let particle_rate = match &target {
                key_selection::TrackTarget::Effect(index) => layer
                    .effects
                    .get(*index)
                    .is_some_and(|effect| effect.kind == "particles" && track.property == "rate"),
                key_selection::TrackTarget::Layer => false,
            };
            if track.keys[0].value.is_array() {
                if ui.selectable_value(&mut self.authoring.graph_axis, 0, "X").changed() { self.authoring.graph_value_range = None; }
                if ui.selectable_value(&mut self.authoring.graph_axis, 1, "Y").changed() { self.authoring.graph_value_range = None; }
            }
            let interpolation_modes: &[(&str, &str)] = if particle_rate {
                &[("linear", "Linear"), ("hold", "Hold")]
            } else {
                &[
                    ("linear", "Linear"),
                    ("smooth", "Smooth"),
                    ("hold", "Hold"),
                    ("weighted", "Weighted"),
                ]
            };
            ui.label("Track Default");
            for &(mode, label) in interpolation_modes {
                let response = ui.selectable_label(track.interpolation == mode, label);
                let response = if particle_rate {
                    response.on_hover_text(
                        "Animated continuous particle rate supports Linear and Hold interpolation only.",
                    )
                } else {
                    response
                };
                if response.clicked() {
                    if let key_selection::TrackTarget::Effect(index) = target {
                        let mut document = self.session.snapshot().document;
                        let result = (|| -> Result<(), String> {
                            let effect = document
                                .composition_mut()
                                .layers
                                .iter_mut()
                                .find(|item| item.id == layer.id)
                                .and_then(|item| item.effects.get_mut(index))
                                .ok_or_else(|| "Effect no longer exists".to_owned())?;
                            effect
                                .animation
                                .get_mut(&track.property)
                                .ok_or_else(|| "Effect track no longer exists".to_owned())?
                                .interpolation = mode.to_owned();
                            aetherflow_headless::modifiers::finish_edit(&mut document)
                                .map_err(|error| error.to_string())?;
                            document.validate().map_err(|error| error.to_string())?;
                            Ok(())
                        })();
                        match result {
                            Ok(()) => {
                                self.apply(vec![Command::ReplaceDocument { document }]);
                                self.rebind_effect_key_revision();
                            }
                            Err(error) => self.status = error,
                        }
                    } else {
                        match editor::interpolation(
                            &self.session.snapshot().document,
                            &layer.id,
                            &track.property,
                            mode,
                        ) {
                            Ok(command) => self.apply(vec![command]),
                            Err(error) => self.status = error.to_string(),
                        }
                    }
                }
            }
        });
        fitted
    }

    /// One press/release gesture produces one validated history entry.
    pub(super) fn graph_tangents(&mut self,ui:&mut egui::Ui,layer:&Layer,track:&Track,plot:Rect,bounds:[f64;2])->(Track,bool){
        let visible=[track.clone()];let target=self.authoring.graph_target.clone();
        self.graph_handle_scope(layer,&target,&visible);
        let (previews,mut busy)=self.update_group_tangent(ui,layer,&visible);
        let candidate=previews.get(&track.property).cloned().unwrap_or_else(||track.clone());
        let snap=self.session.snapshot();let (start,span)=self.timeline_view(&snap.document);let fps=snap.document.composition().fps.seconds();let axis=self.authoring.graph_axis;
        let scale=graph_speed::display_scale(&track.property,matches!(&target,key_selection::TrackTarget::Effect(_)));
        let screen=|f:f64,v:f64|egui::pos2(plot.left()+plot.width()*((f-start)/span)as f32,plot.bottom()-plot.height()*((v-bounds[0])/(bounds[1]-bounds[0]))as f32);
        let points=handle_points(&candidate,axis,fps,scale,&screen,&layer.id,target);
        let pos=ui.input(|i|i.pointer.interact_pos());
        if !busy&&self.authoring.graph_marquee.is_none()&&ui.input(|i|i.pointer.primary_pressed())&&pos.is_some_and(|p|plot.intersect(ui.clip_rect()).contains(p)&&ui.ctx().layer_id_at(p)==Some(ui.layer_id())){
            let nearest_key=track.keys.iter().map(|k|{
                let v=k.value.as_f64().or_else(||k.value.get(axis).and_then(|v|v.as_f64())).unwrap_or(0.)*scale;
                pos.unwrap().distance(screen(k.time.seconds()*fps,v))
            }).fold(f32::INFINITY,f32::min);
            if let Some((id,index,_,_))=points.iter().filter(|(id,_,_,end)|pos.unwrap().distance(*end)<7.&&(pos.unwrap().distance(*end)<nearest_key||self.authoring.graph_handles.contains(id))).min_by(|a,b|pos.unwrap().distance(a.3).total_cmp(&pos.unwrap().distance(b.3))){
                self.begin_group_tangent(ui,layer,track,*index,id.incoming,axis,&visible,plot,bounds,pos.unwrap());busy=true;
            }
        }
        for (id,index,a,b) in points{
            if self.authoring.graph_drag.is_some()||!plot.contains(b){continue;}
            let selected=self.authoring.graph_handles.contains(&id);let key_selected=self.authoring.selected_keys.contains(&id.key);
            let color=graph_multi::channel_color(&track.property,axis);let color=if selected||key_selected{color}else{color.gamma_multiply(0.5)};
            ui.interact(Rect::from_center_size(b,Vec2::splat(14.)),ui.id().with(("temporal_handle",&layer.id,&track.property,axis,index,id.incoming)),egui::Sense::hover()).on_hover_text("Temporal handle · Shift/Cmd select · drag selected handles · Shift snaps · Esc cancels").on_hover_cursor(egui::CursorIcon::Grab);
            ui.painter().with_clip_rect(plot).line_segment([a,b],egui::Stroke::new(1.,color));
            ui.painter().with_clip_rect(plot).circle(b,if selected{5.}else{4.},if selected{Color32::WHITE}else{Color32::TRANSPARENT},egui::Stroke::new(1.5,color));
        }
        (candidate,busy)
    }}

#[cfg(test)]
mod effect_graph_tests {
    use super::*;

    fn document(weighted: bool) -> Document {
        let mut doc = editor::blank();
        let mut effect = aetherflow_headless::effects::default_effect("glow");
        effect.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: if weighted { "weighted" } else { "linear" }.into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(1.0),
                        tangents: weighted.then(Default::default),
                    },
                    aetherflow_headless::document::Key {
                        time: Time::new(2, 1).unwrap(),
                        value: serde_json::json!(3.0),
                        tangents: weighted.then(Default::default),
                    },
                ],
            },
        );
        doc.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        if weighted {
            editor::feature(&mut doc, "eased-tracks.v1");
            editor::feature(&mut doc, "weighted-tangents.v1");
        }
        doc
    }

    fn studio(weighted: bool) -> Studio {
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.session = Session::new(document(weighted)).unwrap();
        studio.selected = studio.session.snapshot().document.composition().layers[0]
            .id
            .clone();
        studio.authoring.graph_target = key_selection::TrackTarget::Effect(0);
        studio.authoring.graph_property = "amount".into();
        studio
            .authoring
            .selected_keys
            .insert(key_selection::effect_key_id(
                &studio.selected,
                0,
                "amount",
                Time::new(0, 1).unwrap(),
            ));
        let snapshot = studio.session.snapshot();
        studio.authoring.effect_key_revision = Some((snapshot.session_id, snapshot.revision));
        studio
    }

    fn click(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn selected_keys_graph_menu_edits_only_selected_key_side() {
        use aetherflow_headless::document::TemporalMode;
        let mut s = studio(false);
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        let paint = |s: &mut Studio, events| {
            ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 360.))),
                events, ..Default::default()
            }, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let layer = s.layer().unwrap();
                    s.graph_controls(ui, &layer);
                });
            })
        };
        let text_pos = |output: &egui::FullOutput, wanted: &str| {
            output.shapes.iter().find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    (text.galley.text() == wanted).then_some(text.pos + text.galley.size()*0.5)
                } else { None }
            })
        };
        let mut out = paint(&mut s, vec![]);
        let menu = text_pos(&out, "Selected Keys").expect("visible selected-key menu");
        out.textures_delta.clear();
        for pressed in [true, false] {
            out=paint(&mut s, vec![egui::Event::PointerMoved(menu), click(menu, pressed)]);
            out.textures_delta.clear();
        }
        out=paint(&mut s,vec![]);
        let ease_in=text_pos(&out,"Easy Ease In").expect("visible Ease In menu command");
        out.textures_delta.clear();
        for pressed in [true,false] {
            out=paint(&mut s,vec![egui::Event::PointerMoved(ease_in),click(ease_in,pressed)]);
            out.textures_delta.clear();
        }
        let after=s.session.snapshot().document;
        let track=&after.composition().layers[0].effects[0].animation["amount"];
        let original=&before.composition().layers[0].effects[0].animation["amount"];
        let tangent=track.keys[0].tangents.unwrap();
        assert_eq!(tangent.incoming_mode,Some(TemporalMode::Bezier));
        assert_eq!(tangent.outgoing_mode,None);
        assert_eq!(track.keys[1],original.keys[1]);
        assert_eq!(track.interpolation,original.interpolation);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,before);
    }
    #[test]
    fn effect_graph_interpolation_and_tangent_commits_keep_target_and_layer_tracks_clean() {
        let ctx = egui::Context::default();
        let mut linear_studio = studio(false);
        let original_layer_tracks = linear_studio.layer().unwrap().tracks;
        let mut smooth = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600., 300.),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let layer = linear_studio.layer().unwrap();
                    linear_studio.graph_controls(ui, &layer);
                });
            },
        );
        for shape in &output.shapes {
            if let egui::Shape::Text(text) = &shape.shape {
                if text.galley.text() == "Smooth" {
                    smooth = Some(text.pos + text.galley.size() * 0.5);
                }
            }
        }
        output.textures_delta.clear();
        let smooth = smooth.expect("graph interpolation control");
        for pressed in [true, false] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 300.),
                    )),
                    events: vec![egui::Event::PointerMoved(smooth), click(smooth, pressed)],
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        let layer = linear_studio.layer().unwrap();
                        linear_studio.graph_controls(ui, &layer);
                    });
                },
            );
            output.textures_delta.clear();
        }
        assert_eq!(
            linear_studio.layer().unwrap().effects[0].animation["amount"].interpolation,
            "smooth"
        );
        assert_eq!(linear_studio.layer().unwrap().tracks, original_layer_tracks);
        assert_eq!(
            linear_studio.authoring.graph_target,
            key_selection::TrackTarget::Effect(0)
        );
        assert_eq!(linear_studio.authoring.selected_keys.len(), 1);
        assert_eq!(
            linear_studio.authoring.effect_key_revision,
            Some((
                linear_studio.session.snapshot().session_id,
                linear_studio.session.revision()
            ))
        );

        let mut studio = studio(true);
        let original_layer_tracks = studio.layer().unwrap().tracks;
        let plot = Rect::from_min_max(egui::pos2(20., 20.), egui::pos2(420., 220.));
        let tangent_frame = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut centers = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 300.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let layer = studio.layer().unwrap();
                    let track = layer.effects[0].animation["amount"].clone();
                    studio.graph_tangents(ui, &layer, &track, plot, [0., 4.]);
                },
            );
            for shape in &output.shapes {
                if let egui::Shape::Circle(circle) = &shape.shape {
                    if (circle.radius - 4.).abs() < f32::EPSILON {
                        centers.push(circle.center);
                    }
                }
            }
            output.textures_delta.clear();
            centers
        };
        let handles = tangent_frame(&mut studio, vec![]);
        assert_eq!(
            handles.len(),
            2,
            "both eligible effect handles are visible for independent selection"
        );
        let start = handles[0];
        let destination = start + egui::vec2(0., 12.);
        tangent_frame(
            &mut studio,
            vec![egui::Event::PointerMoved(start), click(start, true)],
        );
        tangent_frame(&mut studio, vec![egui::Event::PointerMoved(destination)]);
        tangent_frame(
            &mut studio,
            vec![
                egui::Event::PointerMoved(destination),
                click(destination, false),
            ],
        );
        assert_ne!(
            studio.layer().unwrap().effects[0].animation["amount"].keys[0].tangents,
            Some(Default::default())
        );
        assert_eq!(studio.layer().unwrap().tracks, original_layer_tracks);
        assert_eq!(
            studio.authoring.graph_target,
            key_selection::TrackTarget::Effect(0)
        );
        assert_eq!(studio.authoring.selected_keys.len(), 1);
        assert_eq!(
            studio.authoring.effect_key_revision,
            Some((
                studio.session.snapshot().session_id,
                studio.session.revision()
            ))
        );
    }

    #[test]
    fn particle_rate_graph_offers_only_linear_and_hold() {
        let mut doc = editor::blank();
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        effect.params.insert("particle_system_version".into(), 2.0);
        effect.animation.insert(
            "rate".into(),
            Track {
                property: "rate".into(),
                interpolation: "linear".into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(2.0),
                        tangents: None,
                    },
                    aetherflow_headless::document::Key {
                        time: Time::new(2, 1).unwrap(),
                        value: serde_json::json!(4.0),
                        tangents: None,
                    },
                ],
            },
        );
        doc.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        let mut studio = studio(false);
        studio.session = Session::new(doc).unwrap();
        studio.selected = studio.session.snapshot().document.composition().layers[0]
            .id
            .clone();
        studio.authoring.graph_target = key_selection::TrackTarget::Effect(0);
        studio.authoring.graph_property = "rate".into();
        let layer = studio.layer().unwrap().clone();
        let context = egui::Context::default();
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600., 300.),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    studio.graph_controls(ui, &layer);
                });
            },
        );
        let labels = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>();
        output.textures_delta.clear();
        assert!(labels.iter().any(|label| label == "Linear"));
        assert!(labels.iter().any(|label| label == "Hold"));
        assert!(!labels.iter().any(|label| label == "Smooth"));
        assert!(!labels.iter().any(|label| label == "Weighted"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tangent_drag_previews_then_commits_once_and_undo_restores() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        let layer = s.layer().unwrap();
        let property = layer.tracks[0].property.clone();
        let command = editor::interpolation(
            &s.session.snapshot().document,
            &layer.id,
            &property,
            "weighted",
        )
        .unwrap();
        s.apply(vec![command]);
        let layer = s.layer().unwrap();
        let track = layer
            .tracks
            .iter()
            .find(|t| t.property == property)
            .unwrap()
            .clone();
        s.select_property_keys(&layer.id, &property, false);
        let axis = 0;
        let component = |v: &serde_json::Value| {
            v.as_f64()
                .or_else(|| v.get(axis).and_then(|v| v.as_f64()))
                .unwrap()
        };
        let values: Vec<_> = track.keys.iter().map(|k| component(&k.value)).collect();
        let low = values.iter().copied().fold(f64::INFINITY, f64::min) - 1.;
        let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 1.;
        let (start, span) = s.timeline_view(&s.session.snapshot().document);
        let fps = s.session.snapshot().document.composition().fps.seconds();
        let plot = Rect::from_min_max(egui::pos2(20., 20.), egui::pos2(820., 320.));
        let frame = (track.keys[0].time.seconds()
            + (track.keys[1].time.seconds() - track.keys[0].time.seconds()) / 3.)
            * fps;
        let p = egui::pos2(
            plot.left() + plot.width() * ((frame - start) / span) as f32,
            plot.bottom() - plot.height() * ((values[0] - low) / (high - low)) as f32,
        );
        let q = p + egui::vec2(25., -20.);
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 400.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    s.graph_tangents(ui, &layer, &track, plot, [low, high]);
                },
            );
            out.textures_delta.clear();
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        run(&mut s, vec![]);
        run(&mut s, vec![]);
        let revision = s.session.revision();
        run(&mut s, vec![egui::Event::PointerMoved(p), button(p, true)]);
        run(&mut s, vec![egui::Event::PointerMoved(q)]);
        assert_eq!(s.session.revision(), revision);
        assert!(s.authoring.tangent_drag.is_some());
        run(&mut s, vec![button(q, false)]);
        assert_eq!(s.session.revision(), revision + 1);
        assert!(s.authoring.tangent_drag.is_none());
        assert_ne!(s.layer().unwrap().tracks, layer.tracks);
        s.history(false);
        assert_eq!(s.layer().unwrap().tracks, layer.tracks);
    }

    #[test]
    fn actual_single_track_two_independent_handles_move_together_without_keys(){
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.sync_fields();
        let layer=s.layer().unwrap();let property=layer.tracks[0].property.clone();
        let command=editor::interpolation(&s.session.snapshot().document,&layer.id,&property,"weighted").unwrap();s.apply(vec![command]);
        let layer=s.layer().unwrap();let track=layer.tracks.iter().find(|t|t.property==property).unwrap().clone();
        s.select_property_keys(&layer.id,&property,false);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let plot=Rect::from_min_max(egui::pos2(20.,20.),egui::pos2(820.,320.));
        let (start,span)=s.timeline_view(&s.session.snapshot().document);let fps=s.session.snapshot().document.composition().fps.seconds();
        let scale=graph_speed::display_scale(&property,false);
        let vals=track.keys.iter().map(|k|k.value.as_f64().or_else(||k.value.get(0).and_then(|x|x.as_f64())).unwrap()*scale).collect::<Vec<_>>();
        let bounds=[vals.iter().copied().fold(f64::INFINITY,f64::min)-10.,vals.iter().copied().fold(f64::NEG_INFINITY,f64::max)+10.];
        let screen=|f:f64,v:f64|egui::pos2(plot.left()+plot.width()*((f-start)/span)as f32,plot.bottom()-plot.height()*((v-bounds[0])/(bounds[1]-bounds[0]))as f32);
        let points=handle_points(&track,0,fps,scale,&screen,&layer.id,key_selection::TrackTarget::Layer);
        let a=points[0].3;let b=points[1].3;
        let run=|s:&mut Studio,events,mods|{let mut e:Vec<egui::Event>=events;e.insert(0,egui::Event::ModifiersChanged(mods));
            let _=ctx.run_ui(egui::RawInput{events:e,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,400.))),..Default::default()},|ui|{s.graph_tangents(ui,&layer,&track,plot,bounds);});};
        let button=|pos,pressed,modifiers|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers};
        let none=egui::Modifiers::NONE;let shift=egui::Modifiers::SHIFT;
        run(&mut s,vec![],none);run(&mut s,vec![],none);
        for (pos,mods) in [(a,none),(b,shift)]{run(&mut s,vec![egui::Event::PointerMoved(pos),button(pos,true,mods)],mods);run(&mut s,vec![button(pos,false,mods)],mods);}
        assert_eq!(s.authoring.graph_handles.len(),2);assert!(s.authoring.selected_keys.is_empty());
        let rev=s.session.revision();let old=s.session.snapshot().document;let dst=a+egui::vec2(15.,-12.);
        run(&mut s,vec![egui::Event::PointerMoved(a),button(a,true,none)],none);
        run(&mut s,vec![egui::Event::PointerMoved(dst)],none);assert_eq!(s.session.revision(),rev);
        run(&mut s,vec![button(dst,false,none)],none);assert_eq!(s.session.revision(),rev+1);
        let after=s.layer().unwrap().tracks.iter().find(|t|t.property==property).unwrap().clone();
        assert_ne!(after.keys[0].tangents,track.keys[0].tangents);assert_ne!(after.keys[1].tangents,track.keys[1].tangents);
        for (a,b) in after.keys.iter().zip(&track.keys){assert_eq!(a.time,b.time);assert_eq!(a.value,b.value);}
        s.history(false);assert_eq!(s.session.snapshot().document,old);
    }

    #[test]
    fn shift_tangent_screen_constraint_nearest_axis_preserves_length_and_flat_fallback(){
        let k=egui::pos2(300.,200.);
        let p=k+egui::vec2(80.,30.);
        let (h,a)=temporal_handle_position(p,k,true,true);
        assert_eq!(a,HandleAxis::Horizontal);assert_eq!(h.y,k.y);
        assert!(((h-k).length()-(p-k).length()).abs()<0.001);
        let p=k+egui::vec2(-12.,-70.);
        let (v,a)=temporal_handle_position(p,k,true,true);
        assert_eq!(a,HandleAxis::Vertical);assert_eq!(v.x,k.x);assert!(v.y<k.y);
        assert!(((v-k).length()-(p-k).length()).abs()<0.001);
        assert_eq!(temporal_handle_position(p,k,false,true),(p,HandleAxis::Free));
        assert_eq!(temporal_handle_position(p,k,true,false),(egui::pos2(p.x,k.y),HandleAxis::Horizontal));
        let p=k+egui::vec2(20.,20.);
        assert_eq!(temporal_handle_position(p,k,true,true).1,HandleAxis::Horizontal,"deterministic 45° boundary");
    }

    #[test]
    fn shift_drag_real_graph_handle_switches_and_releases_without_extra_history(){
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.sync_fields();let layer=s.layer().unwrap();let property=layer.tracks[0].property.clone();
        let command=editor::interpolation(&s.session.snapshot().document,&layer.id,&property,"weighted").unwrap();
        s.apply(vec![command]);let layer=s.layer().unwrap();
        let track=layer.tracks.iter().find(|t|t.property==property).unwrap().clone();
        s.select_property_keys(&layer.id,&property,false);
        let component=|v:&serde_json::Value|v.as_f64().or_else(||v.get(0).and_then(|v|v.as_f64())).unwrap();
        let values=track.keys.iter().map(|k|component(&k.value)).collect::<Vec<_>>();
        assert!(values[1]>values[0]);
        let bounds=[values[0]-40.,values[1]+40.];
        let (start,span)=s.timeline_view(&s.session.snapshot().document);
        let fps=s.session.snapshot().document.composition().fps.seconds();
        // Deliberately anisotropic time/value plot, so raw normalized weight
        // snapping would choose a different angle than the visible graph.
        let plot=Rect::from_min_max(egui::pos2(20.,20.),egui::pos2(820.,320.));
        let screen=|frame:f64,value:f64|egui::pos2(plot.left()+plot.width()*((frame-start)/span)as f32,plot.bottom()-plot.height()*((value-bounds[0])/(bounds[1]-bounds[0]))as f32);
        let a=track.keys[0].time.seconds()*fps;let b=track.keys[1].time.seconds()*fps;
        let k0=screen(a,values[0]);let k1=screen(b,values[1]);
        let h0=track.keys[0].tangents.unwrap_or_default();let h1=track.keys[1].tangents.unwrap_or_default();
        let p0=screen(a+(b-a)*h0.outgoing[0],values[0]+(values[1]-values[0])*h0.outgoing[1]);
        let p1=screen(b+(a-b)*h1.incoming[0],values[1]+(values[0]-values[1])*h1.incoming[1]);
        let ctx=egui::Context::default();
        let paint=|s:&mut Studio,mut events:Vec<egui::Event>,modifiers:egui::Modifiers|{
            let mut candidate=None;
            events.insert(0,egui::Event::ModifiersChanged(modifiers));
            let mut out=ctx.run_ui(egui::RawInput{events,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,400.))),..Default::default()},|ui|{
                candidate=Some(s.graph_tangents(ui,&layer,&track,plot,bounds).0);
            });out.textures_delta.clear();candidate.unwrap()
        };
        let button=|pos,pressed,modifiers|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers};
        let none=egui::Modifiers::NONE;let shift=egui::Modifiers::SHIFT;
        paint(&mut s,vec![],none);paint(&mut s,vec![],none);
        let revision=s.session.revision();
        paint(&mut s,vec![egui::Event::PointerMoved(p0),button(p0,true,none)],none);
        assert!(s.authoring.tangent_drag.is_some());
        let h=k0+egui::vec2(90.,-12.);
        let horizontal=paint(&mut s,vec![egui::Event::PointerMoved(h)],shift).keys[0].tangents.unwrap();
        assert!(horizontal.outgoing[0]>0.);assert_eq!(horizontal.outgoing[1],0.);assert_eq!(horizontal.incoming,h0.incoming);
        let longer=k0+egui::vec2(150.,-15.);
        let longer=paint(&mut s,vec![egui::Event::PointerMoved(longer)],shift).keys[0].tangents.unwrap();
        assert!(longer.outgoing[0]>horizontal.outgoing[0]);assert_eq!(longer.outgoing[1],0.);
        let v=k0+egui::vec2(8.,-55.);
        let vertical=paint(&mut s,vec![egui::Event::PointerMoved(v)],shift).keys[0].tangents.unwrap();
        assert_eq!(vertical.outgoing[0],0.);assert!(vertical.outgoing[1]>0.);assert_eq!(vertical.incoming,h0.incoming);
        let free=paint(&mut s,vec![],none).keys[0].tangents.unwrap();
        assert!(free.outgoing[0]>0.&&free.outgoing[1]>0.,"release Shift at same pointer restores free drag");
        assert_eq!(s.session.revision(),revision,"no history during preview");
        let final_preview=paint(&mut s,vec![button(v,false,shift)],shift);
        assert_eq!(s.session.revision(),revision+1);assert!(s.authoring.tangent_drag.is_none());
        let authored=s.layer().unwrap().tracks.iter().find(|t|t.property==property).unwrap().clone();
        assert_eq!(authored,final_preview);assert_eq!(authored.keys[0].tangents.unwrap(),vertical);
        assert_eq!(vertical.incoming_mode,h0.incoming_mode);assert_eq!(vertical.outgoing_mode,h0.outgoing_mode);
        for (before,after) in track.keys.iter().zip(&authored.keys){assert_eq!(before.time,after.time);assert_eq!(before.value,after.value);}
        assert_eq!(authored.keys[1],track.keys[1]);
        s.history(false);assert_eq!(s.layer().unwrap().tracks,layer.tracks);
        // Opposite/incoming direction obeys the same screen axis and legal
        // time/value influence; release with Escape must not commit.
        let revision=s.session.revision();
        // History clears key selection; restore exact original selection.
        s.select_property_keys(&layer.id,&property,false);
        paint(&mut s,vec![],none);
        paint(&mut s,vec![egui::Event::PointerMoved(p1),button(p1,true,none)],none);
        assert!(s.authoring.tangent_drag.is_some());
        let v=k1+egui::vec2(-8.,55.);
        let incoming=paint(&mut s,vec![egui::Event::PointerMoved(v)],shift).keys[1].tangents.unwrap();
        assert_eq!(incoming.incoming[0],0.);assert!(incoming.incoming[1]>0.);assert_eq!(incoming.outgoing,h1.outgoing);
        paint(&mut s,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:shift}],shift);
        assert!(s.authoring.tangent_drag.is_none());assert_eq!(s.session.revision(),revision);assert_eq!(s.layer().unwrap().tracks,layer.tracks);
        paint(&mut s,vec![button(v,false,none)],none);
        assert_eq!(s.session.revision(),revision);
    }
}
