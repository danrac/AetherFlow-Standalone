//! Selected transform curves use a shared time ruler. Curves with identical
//! authored units overlay on a genuine shared value scale; incompatible unit
//! families have separate labeled plots. Selection and focus are UI-only.
use super::*;
use aetherflow_headless::document::Track;
use std::collections::{BTreeSet,BTreeMap};

#[derive(Clone)]
pub(super) struct KeyDrag {
    layer:String, property:String, axis:usize,
    session:u64, revision:u64, origin:egui::Pos2,
    selected:BTreeSet<key_selection::KeyId>,
    plot:Rect,bounds:[f64;2],span:f64,visible:BTreeSet<String>,compare:bool,
}

fn axis_name(axis:usize)->&'static str{["X","Y","Z"].get(axis).copied().unwrap_or("?")}
fn canonical(property:&str,axis:usize)->String{
    match property{
        "position"|"scale"|"anchor"=>format!("{property}{}",axis_name(axis)),
        _=>property.to_owned()
    }
}
/// Stable channel palette, never dependent on selection order. Combined and
/// separated X/Y aliases deliberately share colors.
pub(super) fn channel_color(property:&str,axis:usize)->Color32{
    let property=canonical(property,axis);
    let rgb=match property.as_str(){
        "positionX"|"objectPositionX"=>[238,111,117],
        "positionY"|"objectPositionY"=>[103,207,148],
        "objectPositionZ"=>[101,159,246],
        "scaleX"|"objectScaleX"=>[94,188,248],
        "scaleY"|"objectScaleY"=>[86,219,208],
        "objectScaleZ"=>[159,184,246],
        "rotation"=>[185,139,242],
        "objectRotationX"=>[234,139,184],
        "objectRotationY"=>[189,150,242],
        "objectRotationZ"=>[144,119,244],
        "opacity"=>[244,197,100],
        "anchorX"=>[239,159,106],"anchorY"=>[174,207,91],
        _=>{
            let palette=[[226,154,112],[120,199,227],[225,141,203],[175,205,112],[160,151,240],[237,178,84],[100,213,176],[207,183,229]];
            let hash=property.bytes().fold(0x811c9dc5u32,|h,b|(h^b as u32).wrapping_mul(0x01000193));
            palette[hash as usize%palette.len()]
        }
    };
    Color32::from_rgb(rgb[0],rgb[1],rgb[2])
}
pub(super) fn row_swatches(property:&str,track:Option<&Track>)->Vec<Color32>{
    let count=track.map_or(0,curve_count);
    (0..count).map(|a|channel_color(property,a)).collect()
}
fn curve_count(t:&Track)->usize{
    t.keys.first().map_or(0,|k|if k.value.is_number(){1}else if let Some(v)=k.value.as_array(){if v.iter().all(|x|x.is_number()){v.len().min(3)}else{0}}else{0})
}
#[derive(Clone,Debug,PartialEq,Eq,PartialOrd,Ord)]
enum Unit { Pixels, Scene, Percent, Degrees, Native(String) }
impl Unit{
    fn label(&self)->&str{match self{Self::Pixels=>"px",Self::Scene=>"scene units",Self::Percent=>"%",Self::Degrees=>"°",Self::Native(_)=>"native values"}}
}
fn unit(property:&str)->Unit{
    if graph_speed::display_scale(property,false)==100.{return Unit::Percent;}
    if matches!(property,"position"|"positionX"|"positionY"|"anchor"){return Unit::Pixels;}
    if property.starts_with("objectPosition"){return Unit::Scene;}
    if property=="rotation"||property.starts_with("objectRotation"){return Unit::Degrees;}
    Unit::Native(property.to_owned())
}
#[derive(Clone)]
struct Curve {track:Track,axis:usize,label:String,color:Color32}
impl Curve{
    fn component(&self,v:&serde_json::Value)->f64{self.raw(v)*graph_speed::display_scale(&self.track.property,false)}
    fn raw(&self,v:&serde_json::Value)->f64{v.as_f64().or_else(||v.get(self.axis).and_then(|v|v.as_f64())).unwrap_or(0.)}
    fn is_active(&self,s:&Studio)->bool{s.authoring.graph_property==self.track.property&&s.authoring.graph_axis==self.axis}
}
fn curves(layer:&Layer,properties:&BTreeSet<String>)->BTreeMap<Unit,Vec<Curve>>{
    let mut groups=BTreeMap::<Unit,Vec<Curve>>::new();
    for t in layer.tracks.iter().filter(|t|properties.contains(&t.property)){
        let label=aetherflow_headless::mask_animation::property_label(layer,&t.property);
        let count=curve_count(t);
        for axis in 0..count{
            let label=if count>1{format!("{label} {} · shared keys",axis_name(axis))}else{label.clone()};
            groups.entry(unit(&t.property)).or_default().push(Curve{track:t.clone(),axis,label,color:channel_color(&t.property,axis)});
        }
    }
    groups
}
fn screen(plot:Rect,start:f64,span:f64,bounds:[f64;2],frame:f64,value:f64)->egui::Pos2{
    egui::pos2(plot.left()+plot.width()*((frame-start)/span)as f32,
        plot.bottom()-plot.height()*((value-bounds[0])/(bounds[1]-bounds[0]))as f32)
}
fn group_bounds(curves:&[Curve],layer:&Layer,visible:[f64;2],fps:f64,overshoot:bool)->[f64;2]{
    let mut lo=f64::INFINITY;let mut hi=f64::NEG_INFINITY;
    for c in curves{
        for k in &c.track.keys{let v=c.component(&k.value);lo=lo.min(v);hi=hi.max(v);}
        for (i,k) in c.track.keys.iter().enumerate(){for incoming in [false,true]{
            if let Some((j,w))=graph_tangents::editable_handle(&c.track,i,incoming){
                let a=c.component(&k.value);let b=c.component(&c.track.keys[j].value);
                let v=a+(b-a)*w[1];lo=lo.min(v);hi=hi.max(v);
            }
        }}
        // Actual evaluator including expressions and interpolation, not a
        // normalized display surrogate. Sampling also covers overshoot.
        for i in 0..=64{
            let f=visible[0]+visible[1]*i as f64/64.;
            if let Ok(t)=Time::new((f/fps*1e6).round()as i64,1_000_000){
                if let Ok(v)=evaluate::value(layer,&c.track.property,t){
                    let v=c.component(&v);lo=lo.min(v);hi=hi.max(v);
                }
            }
        }
    }
    if !lo.is_finite()||!hi.is_finite(){return [0.,1.];}
    let p=((hi-lo)*if overshoot{0.75}else{0.15}).max(0.1);[lo-p,hi+p]
}
impl Studio{
    fn channel_context(&self,layer:&str)->(u64,String,String){
        let snap=self.session.snapshot();(snap.session_id,snap.document.composition().id.clone(),layer.to_owned())
    }
    pub(super) fn remember_graph_channel_row(&mut self,layer:&str,property:&str,add:bool){
        let context=self.channel_context(layer);
        if self.authoring.graph_channel_context.as_ref()!=Some(&context)||!add{
            self.authoring.graph_channels.clear();
        }
        if add && self.authoring.graph_channels.is_empty(){
            self.authoring.graph_channels.extend(self.authoring.selected_keys.iter().filter(|k|k.layer==layer&&k.target==key_selection::TrackTarget::Layer).map(|k|k.property.clone()));
        }
        self.authoring.graph_channel_context=Some(context);
        self.authoring.graph_channels.insert(property.to_owned());
    }
    /// Dropdown on a visible selected curve changes focus. Choosing an
    /// unrelated curve is an explicit new single-channel view.
    pub(super) fn focus_graph_channel_row(&mut self,layer:&str,property:&str){
        if self.authoring.graph_target!=key_selection::TrackTarget::Layer{return;}
        let context=self.channel_context(layer);
        if self.authoring.graph_channel_context.as_ref()!=Some(&context)||!self.authoring.graph_channels.contains(property){
            self.authoring.graph_channels.clear();self.authoring.graph_channels.insert(property.to_owned());
            self.authoring.graph_channel_context=Some(context);
        }
    }
    pub(super) fn remember_graph_key_focus(&mut self,layer:&str,property:&str,mods:egui::Modifiers){
        // Compare displays all authored numeric tracks without changing the
        // ordinary row-derived visibility selection.
        if self.authoring.graph_compare{return;}
        let context=self.channel_context(layer);
        if self.authoring.graph_channel_context.as_ref()==Some(&context)&&!self.authoring.graph_channels.contains(property){
            if !mods.shift&&!mods.command{self.authoring.graph_channels.clear();}
            self.authoring.graph_channels.insert(property.to_owned());
        }
    }
    pub(super) fn graph_channel_properties(&self,layer:&Layer,target:&key_selection::TrackTarget,tracks:&[Track])->BTreeSet<String>{
        if *target!=key_selection::TrackTarget::Layer{return BTreeSet::new();}
        let context=self.channel_context(&layer.id);
        let mut set=if self.authoring.graph_channel_context.as_ref()==Some(&context){self.authoring.graph_channels.clone()}else{BTreeSet::new()};
        if set.is_empty(){
            set.extend(self.authoring.selected_keys.iter().filter(|k|k.layer==layer.id&&k.target==*target).map(|k|k.property.clone()));
        }
        set.retain(|p|tracks.iter().any(|t|&t.property==p&&curve_count(t)>0));
        set
    }
    pub(super) fn graph_selected_curves(&mut self,ui:&mut egui::Ui,doc:&Document,layer:&Layer,target:&key_selection::TrackTarget)->bool{
        let compare=self.authoring.graph_compare&&*target==key_selection::TrackTarget::Layer;
        let selected=if compare{layer.tracks.iter().filter(|t|curve_count(t)>0).map(|t|t.property.clone()).collect()}else{self.graph_channel_properties(layer,target,&layer.tracks)};
        let count=layer.tracks.iter().filter(|t|selected.contains(&t.property)).map(curve_count).sum::<usize>();
        if (!compare&&selected.len()<2)||(compare&&count<2){self.authoring.graph_multi_drag=None;return false;}
        // Capture row-derived membership so editing individual keys does not
        // silently collapse the chosen visible channel set.
        if !compare{
            self.authoring.graph_channel_context=Some(self.channel_context(&layer.id));
            self.authoring.graph_channels=selected.clone();
        }
        // Comparison retains one true independent y range per component,
        // but uses the same editable hit/drag/marquee router as normal graphs.
        let normal=curves(layer,&selected);
        let groups:Vec<(Unit,Vec<Curve>)>=if compare {normal.into_iter().flat_map(|(u,cs)|cs.into_iter().map(move |c|(u.clone(),vec![c]))).collect()}else{normal.into_iter().collect()};
        if groups.is_empty(){return false;}
        if !groups.iter().flat_map(|(_,cs)|cs).any(|c|c.is_active(self)){
            let c=groups.iter().flat_map(|(_,cs)|cs).next().unwrap();self.authoring.graph_property=c.track.property.clone();self.authoring.graph_axis=c.axis;
        }
        let visible=layer.tracks.iter().filter(|t|selected.contains(&t.property)).cloned().collect::<Vec<_>>();
        self.graph_handle_scope(layer,target,&visible);
        let (tangent_previews,tangent_busy)=self.update_group_tangent(ui,layer,&visible);
        let snap=self.session.snapshot();
        let cancelled=ui.input(|i|i.key_pressed(egui::Key::Escape)||!i.focused);
        if cancelled||self.authoring.graph_multi_drag.as_ref().is_some_and(|d|d.session!=snap.session_id||d.revision!=snap.revision||d.layer!=layer.id||d.visible!=selected||d.compare!=compare){
            self.authoring.graph_multi_drag=None;

        }
        let mut key_previews=BTreeMap::<String,Track>::new();let mut moved_selection=None;let mut moved_handles=None;
        if let Some(d)=self.authoring.graph_multi_drag.clone(){
            if let Some(pos)=ui.input(|i|i.pointer.interact_pos()){
                if pos.distance(d.origin)>2.{
                    let df=(((pos.x-d.origin.x)/d.plot.width())as f64*d.span).round()as i64;
                    let dv=((d.origin.y-pos.y)/d.plot.height())as f64*(d.bounds[1]-d.bounds[0]);
                    let values=visible.iter().filter(|t|(!d.compare||dv!=0.)&&unit(&t.property)==unit(&d.property)).filter_map(|t|{
                        let axis=if curve_count(t)==1{0}else{d.axis};
                        (axis<curve_count(t)).then_some((t.property.clone(),(axis,dv/graph_speed::display_scale(&t.property,false))))
                    }).collect::<BTreeMap<_,_>>();
                    if let Ok((candidate,moved))=key_selection::moved_graph_keys_group(doc,&d.selected,df,&values,&d.layer){
                        if let Some(l)=candidate.composition().layers.iter().find(|l|l.id==d.layer){key_previews=l.tracks.iter().map(|t|(t.property.clone(),t.clone())).collect();}
                        moved_selection=Some(moved.clone());
                        moved_handles=Some(graph_tangents::moved_handle_selection(&self.authoring.graph_handles,&d.selected,&moved));
                        if ui.input(|i|i.pointer.primary_released()){
                            self.authoring.graph_multi_drag=None;
                            if candidate!=*doc{
                                // Rebind selected handles attached to moved keys
                                // by exact rational time shift in each track.
                                let handles=self.authoring.graph_handles.clone();
                                let mut selection=self.authoring.selected_keys.clone();for k in &d.selected{selection.remove(k);}selection.extend(moved.iter().cloned());
                                self.apply(vec![Command::ReplaceDocument{document:candidate}]);self.authoring.selected_keys=selection;
                                self.authoring.graph_handles=graph_tangents::moved_handle_selection(&handles,&d.selected,&moved);
                                self.authoring.graph_handle_revision=Some(self.session.revision());
                            }
                        }
                    }
                }
            }
            if ui.input(|i|i.pointer.primary_released()){self.authoring.graph_multi_drag=None;}
            ui.ctx().request_repaint();
        }
        if !compare{ui.horizontal_wrapped(|ui|{
            for c in groups.iter().flat_map(|(_,cs)|cs){
                if ui.selectable_label(c.is_active(self),egui::RichText::new(format!("● {}",c.label)).color(c.color)).on_hover_text("Focus this visible curve to edit its own keys and tangents").clicked(){
                    self.authoring.graph_property=c.track.property.clone();self.authoring.graph_axis=c.axis;self.authoring.graph_value_range=None;
                    self.authoring.tangent_drag=None;self.authoring.graph_multi_drag=None;
                }
            }
        });}
        let height=if compare{((ui.available_height()-8.)/groups.len()as f32-22.).clamp(72.,158.)}else{((ui.available_height()-8.)/groups.len()as f32).max(128.)};
        let (start,span)=self.timeline_view(doc);let fps=doc.composition().fps.seconds();
        let frames=editor::timeline_frames(doc).unwrap_or(1).max(2);
        let mut all_keys=vec![];let mut all_handles=vec![];let mut all_bounds=Rect::NOTHING;
        egui::ScrollArea::vertical().id_salt("selected_graph_unit_groups").auto_shrink([false,false]).show(ui,|ui|{
            for (unit,curves) in &groups{
                ui.push_id(if compare{format!("compare:{}:{}",curves[0].track.property,curves[0].axis)}else{format!("{unit:?}")},|ui|{
                    let bounds=group_bounds(curves,layer,[start,span],fps,self.authoring.graph_overshoot);
                    if compare{let c=&curves[0];
                        if ui.selectable_label(c.is_active(self),egui::RichText::new(format!("{}  [{:.2}, {:.2}]",c.label,bounds[0],bounds[1])).color(c.color)).on_hover_text("Focus this curve without changing selected keys").clicked(){
                            self.authoring.graph_property=c.track.property.clone();self.authoring.graph_axis=c.axis;self.authoring.graph_value_range=None;
                        }
                    }
                    let (rect,response)=ui.allocate_exact_size(egui::vec2(ui.available_width(),height),egui::Sense::click_and_drag());
                    let plot=rect.shrink2(egui::vec2(0.,15.));
                    #[cfg(test)]
                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("graph-multi-group",format!("{unit:?}"))),plot));
                    if curves.iter().any(|c|c.is_active(self)){self.authoring.graph_plot=Some(plot);}
                    let project=|f,v|screen(plot,start,span,bounds,f,v);
                    let painter=ui.painter().with_clip_rect(rect);
                    painter.rect_filled(rect,2.,Color32::from_rgb(21,23,29));
                    for i in 0..=4{
                        let v=bounds[0]+(bounds[1]-bounds[0])*i as f64/4.;
                        let y=project(start,v).y;
                        painter.hline(plot.x_range(),y,egui::Stroke::new(0.5,Color32::from_gray(55)));
                        painter.text(egui::pos2(plot.left()+4.,y),egui::Align2::LEFT_BOTTOM,format!("{v:.2} {}",unit.label()),egui::FontId::monospace(10.),Color32::GRAY);
                    }
                    for i in 0..=4{
                        let f=start+span*i as f64/4.;
                        let x=project(f,bounds[0]).x;
                        painter.vline(x,plot.y_range(),egui::Stroke::new(0.5,Color32::from_gray(45)));
                        painter.text(egui::pos2(x,rect.bottom()-2.),egui::Align2::LEFT_BOTTOM,format!("{f:.0}f"),egui::FontId::monospace(9.),Color32::GRAY);
                    }
                    let pointer=ui.input(|i|i.pointer.interact_pos());
                    // One deterministic nearest hit across every overlaid
                    // curve, stable focus breaks exact overlap ties.
                    let mut key_hits=Vec::new();
                    let mut handle_hits=Vec::new();
                    for (ci,c) in curves.iter().enumerate(){
                        for (ki,k) in c.track.keys.iter().enumerate(){
                            let p=project(k.time.seconds()*fps,c.component(&k.value));
                            if plot.contains(p){key_hits.push((ci,ki,p));
                                #[cfg(test)]
                                ui.ctx().data_mut(|d|{d.insert_temp(egui::Id::new(("graph-multi-key",&c.track.property,c.axis,ki)),p);if compare{d.insert_temp(egui::Id::new(("compare-key",&c.track.property,c.axis,ki)),p);}});
                            }
                        }
                        let typed=graph_tangents::handle_points(&c.track,c.axis,fps,graph_speed::display_scale(&c.track.property,false),&project,&layer.id,target.clone());
                        #[cfg(test)]
                        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("graph-multi-handles",&c.track.property,c.axis)),typed.iter().map(|(_,_,a,b)|(*a,*b)).collect::<Vec<_>>()));
                        for (id,index,_,p) in typed{
                            if plot.intersect(ui.clip_rect()).contains(p){handle_hits.push((ci,index,id,p));}
                        }
                    }
                    all_bounds=all_bounds.union(plot);
                    all_keys.extend(key_hits.iter().filter(|(_,_,p)|ui.clip_rect().contains(*p)).map(|(ci,ki,p)|{
                        let c=&curves[*ci];(key_selection::key_id(&layer.id,&c.track.property,c.track.keys[*ki].time),Rect::from_center_size(*p,Vec2::splat(9.)))
                    }));
                    all_handles.extend(handle_hits.iter().map(|(_,_,id,p)|(id.clone(),Rect::from_center_size(*p,Vec2::splat(9.)))));
                    if let Some(pos)=pointer.filter(|_|response.contains_pointer()){
                        if let Some((ci,ki,_))=key_hits.iter().filter(|(_,_,p)|p.distance(pos)<10.).min_by(|(_,_,p),(_,_,q)|p.distance(pos).total_cmp(&q.distance(pos))){
                            let c=&curves[*ci];let k=&c.track.keys[*ki];
                            response.clone().on_hover_text(format!("{} · {:.3} {} · frame {:.0}",c.label,c.component(&k.value),unit.label(),k.time.seconds()*fps));
                        }
                    }
                    if response.secondary_clicked(){
                        if let Some(pos)=response.interact_pointer_pos(){
                            if let Some((ci,ki,_))=key_hits.iter().filter(|(_,_,p)|p.distance(pos)<10.).min_by(|(_,_,p),(_,_,q)|p.distance(pos).total_cmp(&q.distance(pos))){
                                let c=&curves[*ci];let k=&c.track.keys[*ki];
                                let id=key_selection::key_id(&layer.id,&c.track.property,k.time);
                                if !self.authoring.selected_keys.contains(&id){self.authoring.graph_handles.clear();}
                                self.authoring.graph_axis=c.axis;
                                self.select_key(&layer.id,&c.track.property,k.time,egui::Modifiers::NONE);
                                self.authoring.graph_plot=Some(plot);
                            }
                        }
                    }
                    response.context_menu(|ui|{ui.add_enabled_ui(!self.authoring.selected_keys.is_empty(),|ui|self.key_ease_menu(ui));});
                    let press=ui.input(|i|i.pointer.primary_pressed())&&pointer.is_some_and(|p|plot.intersect(ui.clip_rect()).contains(p)&&ui.ctx().layer_id_at(p)==Some(ui.layer_id()))&&!cancelled
                        &&!tangent_busy&&self.authoring.tangent_drag.is_none()&&self.authoring.graph_multi_drag.is_none()&&self.authoring.graph_marquee.is_none();
                    if press{
                        let pos=pointer.unwrap();let mods=ui.input(|i|i.modifiers);
                        let key_hit=key_hits.iter().filter(|(_,_,p)|ui.clip_rect().contains(*p)&&p.distance(pos)<10.).min_by(|(a,_,p),(b,_,q)|p.distance(pos).total_cmp(&q.distance(pos)).then_with(||curves[*b].is_active(self).cmp(&curves[*a].is_active(self))));
                        let handle_hit=handle_hits.iter().filter(|(_,_,_,p)|p.distance(pos)<7.).min_by(|(a,_,_,p),(b,_,_,q)|p.distance(pos).total_cmp(&q.distance(pos)).then_with(||curves[*b].is_active(self).cmp(&curves[*a].is_active(self))));
                        if let Some((ci,index,id,_))=handle_hit.filter(|h|key_hit.is_none_or(|k|h.3.distance(pos)<k.2.distance(pos)||self.authoring.graph_handles.contains(&h.2))){
                            let c=&curves[*ci];self.authoring.graph_property=c.track.property.clone();self.authoring.graph_axis=c.axis;self.authoring.graph_plot=Some(plot);
                            self.begin_group_tangent(ui,layer,&c.track,*index,id.incoming,c.axis,&visible,plot,bounds,pos);
                        }else if let Some((ci,ki,center))=key_hit{
                            let c=&curves[*ci];let k=&c.track.keys[*ki];let id=key_selection::key_id(&layer.id,&c.track.property,k.time);
                            if !mods.shift&&!mods.command&&!self.authoring.selected_keys.contains(&id){self.authoring.graph_handles.clear();}
                            self.authoring.graph_axis=c.axis;self.authoring.graph_plot=Some(plot);
                            // The hit radius chooses one nearest key; Shift
                            // addresses its coincident stack, not every nearby
                            // key within that much larger click radius. A
                            // quarter logical pixel only absorbs projection
                            // rounding. Dedup IDs for combined/vector curves.
                            let mut coincident=BTreeSet::new();
                            if mods.shift{
                                coincident.extend(key_hits.iter().filter(|(_,_,p)|
                                    ui.clip_rect().contains(*p)&&p.distance(*center)<=0.25
                                ).map(|(ci,ki,_)|{
                                    let hit=&curves[*ci];
                                    key_selection::key_id(&layer.id,&hit.track.property,hit.track.keys[*ki].time)
                                }));
                            }
                            if coincident.len()>1{
                                self.select_coincident_graph_keys(&layer.id,&c.track.property,&coincident,mods);
                            }else{
                                self.select_key(&layer.id,&c.track.property,k.time,mods);
                            }
                            if self.authoring.selected_keys.contains(&id){
                                let selected_keys=self.authoring.selected_keys.iter().filter(|k|k.layer==layer.id&&k.target==*target&&selected.contains(&k.property)).cloned().collect();
                                self.authoring.graph_multi_drag=Some(KeyDrag{layer:layer.id.clone(),property:c.track.property.clone(),axis:c.axis,session:snap.session_id,revision:snap.revision,origin:pos,selected:selected_keys,plot,bounds,span,visible:selected.clone(),compare});
                            }
                            self.authoring.graph_scrub=false;
                        }else{self.begin_graph_marquee(ui,layer,pos);}
                    }
                    let previews=curves.iter().map(|c|(c,key_previews.get(&c.track.property).or_else(||tangent_previews.get(&c.track.property)).cloned().unwrap_or_else(||c.track.clone()))).collect::<Vec<_>>();
                    // Combined vectors intentionally share time/temporal
                    // weights. Reflect the active preview on every visible
                    // component of that underlying track before commit.
                    let changed_tracks=previews.iter().filter(|(c,t)|c.track!=*t).map(|(c,t)|(c.track.property.clone(),t.clone())).collect::<BTreeMap<_,_>>();
                    for (c,t) in previews{
                        let t=changed_tracks.get(&t.property).cloned().unwrap_or(t);
                        for (id,_,a,b) in graph_tangents::handle_points(&t,c.axis,fps,graph_speed::display_scale(&t.property,false),&project,&layer.id,target.clone()){
                            if !plot.contains(b){continue;}
                            let active=moved_handles.as_ref().unwrap_or(&self.authoring.graph_handles).contains(&id);
                            let key_selected=moved_selection.as_ref().unwrap_or(&self.authoring.selected_keys).contains(&id.key);
                            let color=if active||key_selected{c.color}else{c.color.gamma_multiply(0.5)};
                            painter.with_clip_rect(plot).line_segment([a,b],egui::Stroke::new(1.,color));
                            painter.with_clip_rect(plot).circle(b,if active{5.}else{4.},if active{Color32::WHITE}else{Color32::TRANSPARENT},egui::Stroke::new(1.5,color));
                        }
                        let mut preview_layer=layer.clone();
                        if let Some(dst)=preview_layer.tracks.iter_mut().find(|x|x.property==t.property){*dst=t.clone();}
                        let points=(0..=150).filter_map(|i|{let f=start+span*i as f64/150.;let time=Time::new((f/fps*1e6).round()as i64,1_000_000).ok()?;let v=evaluate::value(&preview_layer,&t.property,time).ok()?;Some(project(f,c.component(&v)))}).collect::<Vec<_>>();
                        if points.len()>1{painter.with_clip_rect(plot).add(egui::Shape::line(points,egui::Stroke::new(if c.is_active(self){2.}else{1.5},c.color)));}
                        for k in &t.keys{
                            let p=project(k.time.seconds()*fps,c.component(&k.value));if !plot.contains(p){continue;}
                            let selected=moved_selection.as_ref().unwrap_or(&self.authoring.selected_keys).contains(&key_selection::key_id(&layer.id,&t.property,k.time));
                            painter.circle(p,4.,if selected{Color32::WHITE}else{c.color},egui::Stroke::new(1.2,c.color));
                        }
                    }
                    painter.vline(project(self.frame as f64,0.).x,plot.y_range(),egui::Stroke::new(1.,Color32::from_rgb(237,162,105)));
                });
            }
        });
        if all_bounds.is_positive(){self.update_graph_marquee(ui,layer,all_bounds,&all_keys,&all_handles,[start,span]);}
        true
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn fixture(weighted:bool)->Studio{
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let mut d=editor::demo();
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-red").unwrap();
        aetherflow_headless::channels::split(l,"position").unwrap();
        for t in l.tracks.iter_mut().filter(|t|matches!(t.property.as_str(),"positionX"|"positionY")){
            if t.property=="positionY"{t.keys[1].value=serde_json::json!(230.);}
            if weighted{t.interpolation="weighted".into();for k in &mut t.keys{k.tangents=Some(Default::default());}}
        }
        editor::feature(&mut d,"separate-dimensions.v1");editor::feature(&mut d,"transform-2d.v1");
        if weighted{editor::feature(&mut d,"eased-tracks.v1");editor::feature(&mut d,"weighted-tangents.v1");}
        s.session=Session::new(d).unwrap();s.selected="solid-red".into();s.sync_fields();
        s
    }
    fn choose(s:&mut Studio,mixed:bool){
        let id=s.selected.clone();
        s.select_property_keys(&id,"positionX",false);s.select_property_keys(&id,"positionY",true);
        if mixed{s.select_property_keys(&id,"opacity",true);}
    }
    fn paint(s:&mut Studio,ctx:&egui::Context,mut events:Vec<egui::Event>,mods:egui::Modifiers)->egui::FullOutput{
        events.insert(0,egui::Event::ModifiersChanged(mods));
        ctx.run_ui(egui::RawInput{events,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,600.))),..Default::default()},|ui|{
            let doc=s.session.snapshot().document;let layer=s.layer().unwrap();assert!(s.graph_selected_curves(ui,&doc,&layer,&key_selection::TrackTarget::Layer));
        })
    }
    fn click(pos:egui::Pos2,pressed:bool,modifiers:egui::Modifiers)->egui::Event{egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers}}
    fn track(s:&Studio,property:&str)->Track{s.layer().unwrap().tracks.into_iter().find(|t|t.property==property).unwrap()}
    fn coincident_xyz_fixture(weighted:bool)->Studio{
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let(mut doc,id)=aetherflow_headless::starter::default_cube().unwrap();
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        for (axis,p) in ["objectScaleX","objectScaleY","objectScaleZ"].iter().enumerate(){
            let keys=[(0,1.),(1,1.4+axis as f64*0.25),(2,2.0)].into_iter().map(|(t,v)|
                aetherflow_headless::document::Key{time:Time::new(t,1).unwrap(),value:serde_json::json!(v),tangents:weighted.then(Default::default)}).collect();
            l.tracks.push(Track{property:p.to_string(),keys,interpolation:if weighted{"weighted"}else{"linear"}.into()});
        }
        if weighted{editor::feature(&mut doc,"eased-tracks.v1");editor::feature(&mut doc,"weighted-tangents.v1");}
        s.session=Session::new(doc).unwrap();s.selected=id.clone();s.sync_fields();
        for (i,p) in ["objectScaleX","objectScaleY","objectScaleZ"].iter().enumerate(){
            s.select_property_keys(&id,p,i>0);
        }
        s.authoring.selected_keys.clear();s
    }

    #[test]
    fn compare_visible_independent_strips_marquee_drag_undo_redo_and_regular_mode(){
        for compare in [false,true]{
            let mut s=fixture(false);
            choose(&mut s,false);
            s.authoring.selected_keys.clear();
            s.authoring.graph_compare=compare;
            let ctx=egui::Context::default();let none=egui::Modifiers::NONE;
            paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
            let a=key_pos(&ctx,"positionX",1);let b=key_pos(&ctx,"positionY",1);
            assert!(a.distance(b)>10.0);
            let before=s.session.snapshot().document;let rev=s.session.revision();
            let original_channels=s.authoring.graph_channels.clone();
            tap(&mut s,&ctx,a,none);tap(&mut s,&ctx,b,egui::Modifiers::SHIFT);
            assert_eq!(s.authoring.selected_keys.len(),2,"Shift across visible curves, Compare={compare}");
            tap(&mut s,&ctx,b,egui::Modifiers::COMMAND);
            assert_eq!(s.authoring.selected_keys.len(),1);
            tap(&mut s,&ctx,b,egui::Modifiers::SHIFT);
            assert_eq!(s.authoring.selected_keys.len(),2);
            // Empty-space marquee spans the two plots/curves, selecting only the
            // visible authored key identities; no duplicated overlay key IDs.
            let start=egui::pos2(a.x.min(b.x)-13.,a.y.min(b.y)-13.);
            let end=egui::pos2(a.x.max(b.x)+13.,a.y.max(b.y)+13.);
            if compare{
                // The independently scaled curves place these matching-index
                // keys near their individual top/bottom edges. Expand inside
                // the first plot only, then cross into the next strip.
                let origin=a+egui::vec2(-15., if a.y<b.y {8.} else {-8.});
                let dest=b+egui::vec2(15.,if a.y<b.y {8.}else{-8.});
                // For a cross-strip rectangle, include the origin curve center.
                let origin=egui::pos2(origin.x,if a.y<b.y{a.y-2.}else{a.y+2.});
                paint(&mut s,&ctx,vec![egui::Event::PointerMoved(origin),click(origin,true,none)],none);
                assert!(s.authoring.graph_marquee.is_some(),"compare plot accepts marquee");
                paint(&mut s,&ctx,vec![egui::Event::PointerMoved(dest)],none);
                paint(&mut s,&ctx,vec![click(dest,false,none)],none);
                assert_eq!(s.authoring.selected_keys.len(),2,"marquee spans actual comparison strips");
            }else{
                paint(&mut s,&ctx,vec![egui::Event::PointerMoved(start),click(start,true,none)],none);
                paint(&mut s,&ctx,vec![egui::Event::PointerMoved(end)],none);
                paint(&mut s,&ctx,vec![click(end,false,none)],none);
                assert_eq!(s.authoring.selected_keys.len(),2,"ordinary marquee unchanged");
            }
            assert_eq!(s.session.revision(),rev);
            let dest=a+egui::vec2(-15.,0.);
            paint(&mut s,&ctx,vec![egui::Event::PointerMoved(a),click(a,true,none)],none);
            paint(&mut s,&ctx,vec![egui::Event::PointerMoved(dest)],none);
            assert_eq!(s.session.revision(),rev);
            paint(&mut s,&ctx,vec![click(dest,false,none)],none);
            assert_eq!(s.session.revision(),rev+1,"one transaction for both selected tracks");
            let after=s.session.snapshot().document;
            let old=before.composition().layers.iter().find(|l|l.id==s.selected).unwrap();
            for property in ["positionX","positionY"]{
                let prev=old.tracks.iter().find(|t|t.property==property).unwrap();
                let next=track(&s,property);
                assert_ne!(prev.keys[1].time,next.keys[1].time);
                // Legacy ordinary movement canonicalizes selected numeric values
                // as floats even for a time-only move; compare preserves exact
                // authored JSON when its delta is zero.
                assert_eq!(prev.keys[1].value.as_f64(),next.keys[1].value.as_f64());
                if compare{assert_eq!(prev.keys[1].value,next.keys[1].value);}
                assert_eq!(prev.keys[0],next.keys[0]);
            }
            assert_eq!(old.tracks.iter().find(|t|t.property=="opacity").unwrap(),&track(&s,"opacity"));
            assert_eq!(s.authoring.graph_channels,original_channels,"compare does not mutate ordinary row visibility");
            s.history(false);assert_eq!(s.session.snapshot().document,before);
            s.history(true);assert_eq!(s.session.snapshot().document,after);
            let reopened:Document=serde_json::from_slice(&serde_json::to_vec(&after).unwrap()).unwrap();reopened.validate().unwrap();assert_eq!(after,reopened);
        }
    }
    #[test]
    fn actual_coincident_xyz_shift_selects_group_once_adds_nonoverlap_and_one_undo(){
        let mut s=coincident_xyz_fixture(false);let ctx=egui::Context::default();
        let none=egui::Modifiers::NONE;let shift=egui::Modifiers::SHIFT;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let x=key_pos(&ctx,"objectScaleX",0);let y=key_pos(&ctx,"objectScaleY",0);let z=key_pos(&ctx,"objectScaleZ",0);
        assert_eq!(x,y);assert_eq!(y,z);
        let non=key_pos(&ctx,"objectScaleX",1);assert!(non.distance(key_pos(&ctx,"objectScaleY",1))>10.);
        let rev=s.session.revision();let before=s.session.snapshot().document;
        tap(&mut s,&ctx,x,none);assert_eq!(s.authoring.selected_keys.len(),1,"ordinary click preserves focused single-key semantics");
        tap(&mut s,&ctx,x,shift);assert_eq!(s.authoring.selected_keys.len(),3,"shift on partially selected stack selects every coincident axis exactly once");
        tap(&mut s,&ctx,x,shift);assert!(s.authoring.selected_keys.is_empty(),"shift again toggles complete group off");
        tap(&mut s,&ctx,non,none);assert_eq!(s.authoring.selected_keys.len(),1);
        tap(&mut s,&ctx,x,shift);assert_eq!(s.authoring.selected_keys.len(),4,"nonoverlapping key preserved");
        tap(&mut s,&ctx,non,shift);assert_eq!(s.authoring.selected_keys.len(),3,"ordinary nonoverlapping additive toggle");
        assert_eq!(s.session.revision(),rev);
        let dst=x+egui::vec2(14.,-13.);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(x),click(x,true,none)],none);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(dst)],none);assert_eq!(s.session.revision(),rev);
        paint(&mut s,&ctx,vec![click(dst,false,none)],none);assert_eq!(s.session.revision(),rev+1);
        let mut delta:Option<f64>=None;
        for p in ["objectScaleX","objectScaleY","objectScaleZ"]{
            let old=before.composition().layers.iter().find(|l| l.id==s.selected).unwrap().tracks.iter().find(|t|t.property==p).unwrap();
            let new=track(&s,p);assert_eq!(&old.keys[1..],&new.keys[1..]);
            assert_ne!(old.keys[0].time,new.keys[0].time);
            let dv=new.keys[0].value.as_f64().unwrap()-old.keys[0].value.as_f64().unwrap();
            assert!(dv.abs()>0.001);if let Some(d)=delta{assert!((d-dv).abs()<1e-8);}delta=Some(dv);
        }
        s.history(false);assert_eq!(s.session.snapshot().document,before);
    }
    #[test]
    fn actual_coincident_hit_does_not_collect_merely_nearby_keys_or_command_toggle_group(){
        let mut s=coincident_xyz_fixture(false);
        let mut doc=s.session.snapshot().document;
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==s.selected).unwrap();
        l.tracks.iter_mut().find(|t|t.property=="objectScaleY").unwrap().keys[1].value=serde_json::json!(1.41);
        s.session=Session::new(doc).unwrap();s.sync_fields();
        let id=s.selected.clone();
        for (i,p) in ["objectScaleX","objectScaleY","objectScaleZ"].iter().enumerate(){
            s.select_property_keys(&id,p,i>0);
        }
        s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let a=key_pos(&ctx,"objectScaleX",1);let b=key_pos(&ctx,"objectScaleY",1);
        assert!(a.distance(b)>0.25&&a.distance(b)<10.);
        tap(&mut s,&ctx,a,egui::Modifiers::SHIFT);
        assert_eq!(s.authoring.selected_keys.len(),1);
        assert!(s.authoring.selected_keys.iter().any(|k|k.property=="objectScaleX"));
        let p=key_pos(&ctx,"objectScaleX",0);
        tap(&mut s,&ctx,p,egui::Modifiers::COMMAND);
        assert_eq!(s.authoring.selected_keys.len(),2);
    }
    #[test]
    fn actual_coincident_xyz_marquee_add_subtract_and_handle_priority(){
        let mut s=coincident_xyz_fixture(true);let ctx=egui::Context::default();
        let none=egui::Modifiers::NONE;let shift=egui::Modifiers::SHIFT;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let (_,h)=handle_pos(&ctx,"objectScaleX",0);let p=key_pos(&ctx,"objectScaleX",0);
        // Actual first endpoint is on the plot's left border. Start within
        // the plot but sufficiently far from any key/handle to marquee.
        let non=key_pos(&ctx,"objectScaleZ",1);tap(&mut s,&ctx,non,none);
        let a=p+egui::vec2(15.,-15.);let b=p+egui::vec2(-1.,7.);
        let rev=s.session.revision();
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(a),click(a,true,shift)],shift);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(b)],shift);
        paint(&mut s,&ctx,vec![click(b,false,shift)],shift);
        assert_eq!(s.authoring.selected_keys.len(),4);
        let subtract=egui::Modifiers{shift:true,ctrl:true,..Default::default()};
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(a),click(a,true,subtract)],subtract);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(b)],subtract);
        paint(&mut s,&ctx,vec![click(b,false,subtract)],subtract);
        assert_eq!(s.authoring.selected_keys.len(),1);
        s.authoring.selected_keys.clear();
        tap(&mut s,&ctx,h,shift);
        assert!(s.authoring.selected_keys.is_empty(),"handle press never enrolls nearby keys");
        assert_eq!(s.authoring.graph_handles.len(),1);
        tap(&mut s,&ctx,p,shift);
        assert_eq!(s.authoring.selected_keys.len(),3);
        assert_eq!(s.authoring.graph_handles.len(),1,"shift key stack keeps prior handle selection");
        assert_eq!(s.session.revision(),rev);
    }
    #[test]
    fn selected_same_units_overlay_and_mixed_units_label_distinct_real_scales(){
        let mut s=fixture(false);choose(&mut s,true);
        let l=s.layer().unwrap();let props=s.graph_channel_properties(&l,&key_selection::TrackTarget::Layer,&l.tracks);
        assert_eq!(props,BTreeSet::from(["positionX".into(),"positionY".into(),"opacity".into()]));
        let group=curves(&l,&props);
        assert_eq!(group[&Unit::Pixels].len(),2);assert_eq!(group[&Unit::Percent].len(),1);
        assert_ne!(channel_color("positionX",0),channel_color("positionY",0));
        assert_eq!(channel_color("position",0),channel_color("positionX",0));assert_eq!(channel_color("position",1),channel_color("positionY",0));
        assert_eq!(row_swatches("positionX",Some(&track(&s,"positionX"))),vec![channel_color("positionX",0)]);
        let ctx=egui::Context::default();let mut out=paint(&mut s,&ctx,vec![],egui::Modifiers::NONE);out.textures_delta.clear();
        let mut out=paint(&mut s,&ctx,vec![],egui::Modifiers::NONE);
        use egui::epaint::ColorMode;
        let mut paths=BTreeMap::<String,Vec<egui::Pos2>>::new();
        for clipped in &out.shapes{
            if let egui::Shape::Path(p)=&clipped.shape{
                if p.points.len()==151{
                    for name in ["positionX","positionY","opacity"]{if p.stroke.color==ColorMode::Solid(channel_color(name,0)){paths.insert(name.into(),p.points.clone());}}
                }
            }
        }
        assert_eq!(paths.len(),3,"all selected actual curve paths painted simultaneously");
        let x=&paths["positionX"];let y=&paths["positionY"];assert!(x.iter().zip(y).all(|(a,b)|(a.x-b.x).abs()<0.001));assert!(x.iter().zip(y).any(|(a,b)|(a.y-b.y).abs()>1.));
        let p:Rect=ctx.data_mut(|d|d.get_temp(egui::Id::new(("graph-multi-group","Pixels")))).unwrap();
        let q:Rect=ctx.data_mut(|d|d.get_temp(egui::Id::new(("graph-multi-group","Percent")))).unwrap();
        assert!(p.top()<q.top());assert!((p.left()-q.left()).abs()<0.001&&(p.right()-q.right()).abs()<0.001,"common time axis");
        let opacity_curve=&group[&Unit::Percent][0];let raw=opacity_curve.track.keys[0].value.as_f64().unwrap();assert_eq!(opacity_curve.component(&serde_json::json!(raw)),raw*100.);
        out.textures_delta.clear();
        let id=s.selected.clone();s.select_property_keys(&id,"positionY",false);
        let l=s.layer().unwrap();assert_eq!(s.graph_channel_properties(&l,&key_selection::TrackTarget::Layer,&l.tracks),BTreeSet::from(["positionY".into()]));
        // Reversing selection order does not change the stable palette.
        s.select_property_keys(&id,"positionX",true);assert_eq!(channel_color("positionX",0),row_swatches("positionX",Some(&track(&s,"positionX")))[0]);
    }
    #[test]
    fn real_overlaid_pointer_key_edit_only_moves_its_channel_and_undo(){
        let mut s=fixture(false);choose(&mut s,true);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let p:egui::Pos2=ctx.data_mut(|d|d.get_temp(egui::Id::new(("graph-multi-key","positionX",0usize,1usize)))).unwrap();
        let q=p+egui::vec2(20.,-14.);
        let before=s.session.snapshot().document;let y=track(&s,"positionY");let opacity=track(&s,"opacity");let x=track(&s,"positionX");let revision=s.session.revision();
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(p),click(p,true,none)],none);
        assert!(s.authoring.graph_multi_drag.is_some());assert_eq!(s.authoring.graph_property,"positionX");
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(q)],none);assert_eq!(s.session.revision(),revision);
        paint(&mut s,&ctx,vec![click(q,false,none)],none);
        assert_eq!(s.session.revision(),revision+1);assert_ne!(track(&s,"positionX"),x);assert_eq!(track(&s,"positionY"),y);assert_eq!(track(&s,"opacity"),opacity);
        assert_eq!(s.authoring.graph_channels.len(),3,"editing one key retains all chosen curves");
        s.history(false);assert_eq!(s.session.snapshot().document,before);
    }
    #[test]
    fn real_overlaid_tangent_hit_focuses_other_curve_shift_snaps_and_undo(){
        let mut s=fixture(true);choose(&mut s,false);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;let shift=egui::Modifiers::SHIFT;
        s.authoring.graph_property="positionX".into();s.authoring.graph_axis=0;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let handles:Vec<(egui::Pos2,egui::Pos2)>=ctx.data_mut(|d|d.get_temp(egui::Id::new(("graph-multi-handles","positionY",0usize)))).unwrap();
        assert!(!handles.is_empty());let (key,p)=handles[0];let dest=key+egui::vec2(7.,-30.);
        let before=s.session.snapshot().document;let x=track(&s,"positionX");let y=track(&s,"positionY");let revision=s.session.revision();
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(p),click(p,true,none)],none);
        assert_eq!(s.authoring.graph_property,"positionY");assert!(s.authoring.tangent_drag.is_some());
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(dest)],shift);assert_eq!(s.session.revision(),revision);
        paint(&mut s,&ctx,vec![click(dest,false,shift)],shift);
        assert_eq!(s.session.revision(),revision+1);let after=track(&s,"positionY");assert_ne!(after,y);assert_eq!(after.keys[0].tangents.unwrap().outgoing[0],0.);assert!(after.keys[0].tangents.unwrap().outgoing[1]>0.);
        assert_eq!(track(&s,"positionX"),x);assert_eq!(s.authoring.graph_channels.len(),2);
        s.history(false);assert_eq!(s.session.snapshot().document,before);
    }    fn handle_pos(ctx:&egui::Context,property:&str,index:usize)->(egui::Pos2,egui::Pos2){
        let hs:Vec<(egui::Pos2,egui::Pos2)>=ctx.data_mut(|d|d.get_temp(egui::Id::new(("graph-multi-handles",property,0usize)))).unwrap();hs[index]
    }
    fn key_pos(ctx:&egui::Context,property:&str,index:usize)->egui::Pos2{
        ctx.data_mut(|d|d.get_temp(egui::Id::new(("graph-multi-key",property,0usize,index)))).unwrap()
    }
    fn tap(s:&mut Studio,ctx:&egui::Context,p:egui::Pos2,mods:egui::Modifiers){
        paint(s,ctx,vec![egui::Event::PointerMoved(p),click(p,true,mods)],mods);
        paint(s,ctx,vec![click(p,false,mods)],mods);
    }
    #[test]
    fn actual_multichannel_handle_only_group_drag_relative_weights_and_one_undo(){
        let mut s=fixture(true);choose(&mut s,false);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;let shift=egui::Modifiers::SHIFT;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let (_,a)=handle_pos(&ctx,"positionX",0);let (_,b)=handle_pos(&ctx,"positionY",1);
        tap(&mut s,&ctx,a,none);tap(&mut s,&ctx,b,shift);
        assert_eq!(s.authoring.graph_handles.len(),2);assert!(s.authoring.selected_keys.is_empty());
        tap(&mut s,&ctx,b,egui::Modifiers::COMMAND);assert_eq!(s.authoring.graph_handles.len(),1);
        tap(&mut s,&ctx,b,shift);assert_eq!(s.authoring.graph_handles.len(),2);
        let x=track(&s,"positionX");let y=track(&s,"positionY");let before=s.session.snapshot().document;let rev=s.session.revision();
        let dst=a+egui::vec2(27.,-13.);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(a),click(a,true,none)],none);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(dst)],none);assert_eq!(s.session.revision(),rev);
        paint(&mut s,&ctx,vec![click(dst,false,none)],none);
        let xx=track(&s,"positionX");let yy=track(&s,"positionY");assert_eq!(s.session.revision(),rev+1);
        let xo=x.keys[0].tangents.unwrap().outgoing;let xn=xx.keys[0].tangents.unwrap().outgoing;
        let yi=y.keys[1].tangents.unwrap().incoming;let yn=yy.keys[1].tangents.unwrap().incoming;
        assert_ne!(xo,xn);assert_ne!(yi,yn);
        for axis in 0..2{assert!((yn[axis]-(yi[axis]+xn[axis]-xo[axis]).clamp(0.,1.)).abs()<1e-8);}
        assert_eq!(xx.keys[0].tangents.unwrap().incoming,x.keys[0].tangents.unwrap().incoming);
        assert_eq!(xx.keys[1],x.keys[1]);assert_eq!(yy.keys[0],y.keys[0]);assert_eq!(yy.keys[1].tangents.unwrap().outgoing,y.keys[1].tangents.unwrap().outgoing);
        assert_eq!(xx.keys[0].value,x.keys[0].value);assert_eq!(yy.keys[1].time,y.keys[1].time);
        s.history(false);assert_eq!(s.session.snapshot().document,before);
    }
    #[test]
    fn actual_multichannel_key_group_time_and_same_unit_values_preserve_mixed_handles(){
        let mut s=fixture(true);choose(&mut s,true);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;let shift=egui::Modifiers::SHIFT;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let a=key_pos(&ctx,"positionX",0);let b=key_pos(&ctx,"positionY",0);let c=key_pos(&ctx,"opacity",0);
        tap(&mut s,&ctx,a,none);tap(&mut s,&ctx,b,shift);tap(&mut s,&ctx,c,shift);
        assert_eq!(s.authoring.selected_keys.len(),3);
        let (_,h)=handle_pos(&ctx,"positionY",1);tap(&mut s,&ctx,h,shift);
        assert_eq!(s.authoring.graph_handles.len(),1);
        let before=s.session.snapshot().document;let x=track(&s,"positionX");let y=track(&s,"positionY");let o=track(&s,"opacity");let rev=s.session.revision();
        let dst=a+egui::vec2(20.,-18.);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(a),click(a,true,none)],none);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(dst)],none);
        paint(&mut s,&ctx,vec![click(dst,false,none)],none);
        let xx=track(&s,"positionX");let yy=track(&s,"positionY");let oo=track(&s,"opacity");
        assert_eq!(s.session.revision(),rev+1);assert_eq!(s.authoring.graph_handles.len(),1);
        assert_ne!(xx.keys[0].value,x.keys[0].value);assert_ne!(yy.keys[0].value,y.keys[0].value);
        assert_eq!(oo.keys[0].value,o.keys[0].value,"mixed value units time-only");
        assert_eq!(xx.keys[0].time,yy.keys[0].time);assert_eq!(xx.keys[0].time,oo.keys[0].time);
        assert_eq!(xx.keys[0].tangents,x.keys[0].tangents);assert_eq!(yy.keys[0].tangents,y.keys[0].tangents);
        assert_eq!(xx.keys[1],x.keys[1]);assert_eq!(yy.keys[1],y.keys[1]);assert_eq!(oo.keys[1],o.keys[1]);
        s.history(false);assert_eq!(s.session.snapshot().document,before);
    }
    #[test]
    fn actual_marquee_selects_handle_without_key_and_escape_restores_selection(){
        let mut s=fixture(true);choose(&mut s,false);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let (_,p)=handle_pos(&ctx,"positionX",0);let a=p-egui::vec2(9.,9.);let b=p+egui::vec2(9.,9.);
        let rev=s.session.revision();
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(a),click(a,true,none)],none);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(b)],none);
        paint(&mut s,&ctx,vec![click(b,false,none)],none);
        assert!(s.authoring.graph_handles.iter().any(|h|h.key.property=="positionX"&&!h.incoming));
        assert!(s.authoring.selected_keys.is_empty());assert_eq!(s.session.revision(),rev);
        let selected=s.authoring.graph_handles.clone();
        let dst=p+egui::vec2(21.,-16.);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(p),click(p,true,none)],none);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(dst)],none);
        paint(&mut s,&ctx,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:none}],none);
        paint(&mut s,&ctx,vec![click(dst,false,none)],none);
        assert_eq!(s.session.revision(),rev);assert_eq!(s.authoring.graph_handles,selected);
        // Cancel an additive marquee itself, not only an in-flight tangent.
        let shift=egui::Modifiers::SHIFT;let plot:Rect=ctx.data(|d|d.get_temp(egui::Id::new(("graph-multi-group","Pixels")))).unwrap();
        let blank=egui::pos2(plot.center().x,plot.top()+4.);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(blank),click(blank,true,shift)],shift);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(plot.right_bottom()-egui::vec2(5.,5.))],shift);
        paint(&mut s,&ctx,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:shift}],shift);
        paint(&mut s,&ctx,vec![click(blank,false,shift)],shift);
        assert_eq!(s.authoring.graph_handles,selected);assert!(s.authoring.selected_keys.is_empty());
        tap(&mut s,&ctx,blank,none);assert!(s.authoring.graph_handles.is_empty());assert!(s.authoring.selected_keys.is_empty());
    }
    #[test]
    fn actual_cross_unit_marquee_selects_mixed_keys_and_actual_handles(){
        let mut s=fixture(true);choose(&mut s,true);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let pixels:Rect=ctx.data(|d|d.get_temp(egui::Id::new(("graph-multi-group","Pixels")))).unwrap();
        let percent:Rect=ctx.data(|d|d.get_temp(egui::Id::new(("graph-multi-group","Percent")))).unwrap();
        let (_,h)=handle_pos(&ctx,"positionX",0);
        let a=egui::pos2(h.x+30.,pixels.top()+5.);let b=egui::pos2(pixels.left()+1.,percent.bottom()-1.);
        let revision=s.session.revision();
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(a),click(a,true,none)],none);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(b)],none);
        paint(&mut s,&ctx,vec![click(b,false,none)],none);
        assert!(s.authoring.selected_keys.iter().any(|k|k.property=="positionX"));
        assert!(s.authoring.selected_keys.iter().any(|k|k.property=="positionY"));
        assert!(s.authoring.selected_keys.iter().any(|k|k.property=="opacity"));
        assert!(s.authoring.graph_handles.iter().any(|k|k.key.property=="positionX"));
        assert!(s.authoring.graph_handles.iter().any(|k|k.key.property=="positionY"));
        assert_eq!(s.session.revision(),revision);
    }
    #[test]
    fn independent_scale_xy_graph_group_uses_percent_units_and_never_recombines(){
        let mut s=fixture(true);let mut doc=s.session.snapshot().document;
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==s.selected).unwrap();
        for t in l.tracks.iter_mut(){
            if t.property=="positionX"{t.property="scaleX".into();t.keys[0].value=serde_json::json!(1.0);t.keys[1].value=serde_json::json!(2.0);}
            else if t.property=="positionY"{t.property="scaleY".into();t.keys[0].value=serde_json::json!(1.4);t.keys[1].value=serde_json::json!(2.5);}
        }
        s.session=Session::new(doc).unwrap();s.sync_fields();
        let id=s.selected.clone();s.select_property_keys(&id,"scaleX",false);s.select_property_keys(&id,"scaleY",true);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;let cmd=egui::Modifiers::COMMAND;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let a=key_pos(&ctx,"scaleX",0);let b=key_pos(&ctx,"scaleY",0);
        tap(&mut s,&ctx,a,none);tap(&mut s,&ctx,b,cmd);
        assert_eq!(s.authoring.selected_keys.len(),2);
        let before=s.session.snapshot().document;let x=track(&s,"scaleX");let y=track(&s,"scaleY");let revision=s.session.revision();
        let dst=a+egui::vec2(15.,-15.);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(a),click(a,true,none)],none);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(dst)],none);
        paint(&mut s,&ctx,vec![click(dst,false,none)],none);
        let xx=track(&s,"scaleX");let yy=track(&s,"scaleY");
        let dx=xx.keys[0].value.as_f64().unwrap()-x.keys[0].value.as_f64().unwrap();let dy=yy.keys[0].value.as_f64().unwrap()-y.keys[0].value.as_f64().unwrap();
        assert!(dx.abs()>0.001);assert!((dx-dy).abs()<1e-8);
        assert_eq!(xx.keys[0].tangents,x.keys[0].tangents);assert_eq!(yy.keys[0].tangents,y.keys[0].tangents);
        assert!(!s.layer().unwrap().tracks.iter().any(|t|t.property=="scale"));assert_eq!(s.session.revision(),revision+1);
        s.history(false);assert_eq!(s.session.snapshot().document,before);
    }
    #[test]
    fn handle_only_native_commands_never_fall_through_to_layer_delete_or_clipboard(){
        let mut s=fixture(true);choose(&mut s,false);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let (_,p)=handle_pos(&ctx,"positionX",0);tap(&mut s,&ctx,p,none);
        assert_eq!(s.authoring.graph_handles.len(),1);
        s.authoring.graph=true;s.ux.hover_panel="Timeline".into();
        let before=s.session.snapshot().document;let revision=s.session.revision();
        for action in ["delete","cut","copy","duplicate"]{
            s.dispatch(action,&ctx);
            assert_eq!(s.session.revision(),revision);assert_eq!(s.session.snapshot().document,before);
            assert!(s.status.contains("Tangent handles"));
        }
        s.timeline_command("time_deselect_keys");assert!(s.authoring.graph_handles.is_empty());
        assert_eq!(s.session.revision(),revision);
    }
    #[test]
    fn actual_app_escape_cancels_graph_gesture_without_global_layer_deselect(){
        let mut s=fixture(true);choose(&mut s,false);s.authoring.selected_keys.clear();
        let ctx=egui::Context::default();let none=egui::Modifiers::NONE;
        paint(&mut s,&ctx,vec![],none);paint(&mut s,&ctx,vec![],none);
        let (_,p)=handle_pos(&ctx,"positionX",0);tap(&mut s,&ctx,p,none);
        s.authoring.graph=true;s.ux.hover_panel="Timeline".into();
        let selected=s.authoring.graph_handles.clone();let layer=s.selected.clone();let before=s.session.snapshot().document;let rev=s.session.revision();
        let dst=p+egui::vec2(20.,-15.);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(p),click(p,true,none)],none);
        paint(&mut s,&ctx,vec![egui::Event::PointerMoved(dst)],none);
        assert!(s.authoring.tangent_drag.is_some());
        let _=ctx.run_ui(egui::RawInput{events:vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:none}],screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,600.))),..Default::default()},|_|s.app_shortcuts(&ctx));
        assert!(s.authoring.tangent_drag.is_none());assert_eq!(s.selected,layer);
        assert_eq!(s.authoring.graph_handles,selected);
        paint(&mut s,&ctx,vec![click(dst,false,none)],none);
        assert_eq!(s.session.revision(),rev);assert_eq!(s.session.snapshot().document,before);
    }

}
