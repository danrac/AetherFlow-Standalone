//! Composition-native Position path editing. Dragging previews the geometric
//! path; release commits a single native track edit. It never rewrites time
//! handles or adds a geometry modifier.
use super::*;
use aetherflow_headless::{document::Track,spatial_path as path};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Part{Anchor,Incoming,Outgoing}
#[derive(Clone,Copy)]
struct Hit{index:usize,part:Part,point:egui::Pos2,value:[f64;2]}
struct Drag{
    session:u64,revision:u64,layer:String,time:Time,part:Part,
    press:egui::Pos2,scale:f32,value:[f64;2],original:Track,preview:Track,
}
struct SplitDrag{
    session:u64,revision:u64,layer:String,time:Time,
    press:egui::Pos2,scale:f32,value:[f64;2],
    original:path::SeparatedPath,preview:path::SeparatedPath,
}
#[derive(Default)]
pub(super) struct State{pub enabled:bool,drag:Option<Drag>,split_drag:Option<SplitDrag>}
impl Studio{
    pub(super) fn spatial_path_controls(&mut self,ui:&mut egui::Ui){
        let response=icons::button(ui,icons::Icon::MotionPath,self.authoring.spatial_path.enabled,
            "Motion Path · combined Position Bézier handles or independent X/Y key anchors; hiding overlay retains authored curves");
        #[cfg(test)]ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("composition-path-toolbar-test"),response.rect));
        if response.clicked(){self.authoring.spatial_path.enabled=!self.authoring.spatial_path.enabled;self.authoring.spatial_path.drag=None;self.authoring.spatial_path.split_drag=None;}
        response.context_menu(|ui|{
            ui.small("Motion Path · combined spatial handles or separated X/Y anchors; scalar timing remains independent");
            if ui.button("Clear selected spatial handles").clicked(){self.clear_selected_spatial_handles();ui.close();}
        });
    }
    pub(super) fn clear_selected_spatial_handles(&mut self){
        let Some(layer)=self.layer()else{return;};
        if path::has_separated(&layer){
            self.status="Separated X/Y Position has independent temporal curves, not vector spatial handles. Edit easing in Value Graph.".into();return;
        }
        let Some(mut track)=layer.tracks.iter().find(|t|t.property=="position").cloned()else{return;};
        let selected=track.keys.iter().filter(|k|self.selected_key(&layer.id,"position",k.time)&&k.tangents.is_some_and(|h|h.spatial.is_some())).map(|k|k.time).collect::<Vec<_>>();
        if selected.is_empty(){self.status="Select Position keys with spatial handles first".into();return;}
        for time in selected{
            if let Err(e)=path::set_handle(&mut track,time,true,None).and_then(|_|path::set_handle(&mut track,time,false,None)){
                self.status=e.to_string();return;
            }
        }
        self.apply(vec![Command::Track{layer:layer.id,value:track}]);
    }
    /// Return true only when a real pointer gesture belongs to the motion path.
    /// Existing gizmo, layer drag, hand navigation and point tools retain their
    /// routes when this overlay is off or the pointer hits no path control.
    pub(super) fn spatial_path_overlay(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,doc:&Document,origin:egui::Pos2,scale:f32,canvas:Rect)->bool{
        if !self.authoring.spatial_path.enabled||self.alpha.tool!=alpha::Tool::Select||self.dialog_open()||self.authoring.live_layer.is_some()
            ||!scale.is_finite()||scale<=0.||!ctx.input(|i|i.focused){
            self.authoring.spatial_path.drag=None;self.authoring.spatial_path.split_drag=None;return false;
        }
        let Some(layer)=doc.composition().layers.iter().find(|l|l.id==self.selected)else{
            self.authoring.spatial_path.drag=None;self.authoring.spatial_path.split_drag=None;return false;
        };
        if path::has_separated(layer){
            self.authoring.spatial_path.drag=None;
            return self.separated_path_overlay(ui,ctx,doc,layer,origin,scale,canvas);
        }
        self.authoring.spatial_path.split_drag=None;
        let track=match path::editable(doc,layer){
            Ok(track)=>track,
            Err(e)=>{
                self.authoring.spatial_path.drag=None;
                ui.painter().with_clip_rect(canvas).text(canvas.left_top()+egui::vec2(8.,28.),egui::Align2::LEFT_TOP,e.message,egui::FontId::proportional(11.),Color32::from_gray(170));
                return false;
            }
        };
        let session=self.session.session_id();let revision=self.session.revision();
        if self.authoring.spatial_path.drag.as_ref().is_some_and(|d|d.session!=session||d.revision!=revision||d.layer!=layer.id){
            self.authoring.spatial_path.drag=None;
            self.status="Motion Path gesture expired because project changed".into();return false;
        }
        if self.authoring.spatial_path.drag.is_some()&&ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
            self.authoring.spatial_path.drag=None;return true;
        }
        let to_view=|p:[f64;2]|origin+egui::vec2(p[0] as f32,p[1] as f32)*scale;
        let preview=self.authoring.spatial_path.drag.as_ref().map(|d|&d.preview).unwrap_or(track);
        let mut hits=Vec::new();
        let painter=ui.painter().with_clip_rect(canvas);
        let color=Color32::from_rgb(103,184,255);
        for (index,pair) in preview.keys.windows(2).enumerate(){
            let a=&pair[0];let b=&pair[1];
            let Ok(controls)=path::controls(a,b)else{continue;};
            // Hold skips spatial traversal entirely, so draw no connecting path.
            if evaluate::segment_interpolation(&preview.interpolation,a,b)==Some(evaluate::SegmentInterpolation::Hold){continue;}
            let poly=if path::has_curve(a,b){(0..=24).map(|n|to_view(path::cubic(controls,n as f64/24.))).collect::<Vec<_>>()}
                else{vec![to_view(controls[0]),to_view(controls[3])]};
            painter.add(egui::Shape::line(poly,egui::Stroke::new(1.5,color)));
            let selected_a=self.selected_key(&layer.id,"position",a.time);
            let selected_b=self.selected_key(&layer.id,"position",b.time);
            for (selected,key,part,key_index,anchor,control) in [
                (selected_a,a,Part::Outgoing,index,controls[0],controls[1]),
                (selected_b,b,Part::Incoming,index+1,controls[3],controls[2])
            ]{
                if !selected {continue;}
                let p=to_view(anchor);let q=to_view(control);
                let explicit=match part{Part::Incoming=>path::spatial(key).incoming.is_some(),_=>path::spatial(key).outgoing.is_some()};
                if p.distance(q)<2.{continue;}
                painter.line_segment([p,q],egui::Stroke::new(1.,if explicit{color}else{Color32::from_gray(145)}));
                painter.circle_stroke(q,4.5,egui::Stroke::new(1.5,color));
                if explicit{painter.circle_filled(q,2.5,color);}
                hits.push(Hit{index:key_index,part,point:q,value:[control[0]-anchor[0],control[1]-anchor[1]]});
            }
        }
        for (index,k) in preview.keys.iter().enumerate(){
            let Ok(value)=aetherflow_headless::document::position(&k.value)else{continue;};
            let p=to_view(value);
            let selected=self.selected_key(&layer.id,"position",k.time);
            painter.rect_filled(Rect::from_center_size(p,egui::vec2(7.,7.)),1.,if selected{Color32::WHITE}else{color});
            hits.push(Hit{index,part:Part::Anchor,point:p,value});
        }
        #[cfg(test)]
        ui.data_mut(|data|data.insert_temp(egui::Id::new("spatial-path-test-hits"),hits.iter().map(|h|(h.index,h.part,h.point)).collect::<Vec<_>>()));
        let mut busy=self.authoring.spatial_path.drag.is_some();
        for event in ctx.input(|i|i.events.clone()){
            match event{
                egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:true,modifiers}
                    if canvas.contains(pos)&&ctx.layer_id_at(pos)==Some(ui.layer_id())&&self.authoring.spatial_path.drag.is_none()=>{
                    let hit=hits.iter().filter(|h|h.point.distance(pos)<=8.).min_by(|a,b|a.point.distance_sq(pos).total_cmp(&b.point.distance_sq(pos))).copied();
                    if let Some(hit)=hit{
                        let time=track.keys[hit.index].time;
                        self.select_key(&layer.id,"position",time,modifiers);
                        busy=true;
                        if modifiers.command||modifiers.shift{continue;}
                        if self.session.revision()!=revision||self.session.session_id()!=session{continue;}
                        self.playing=false;
                        self.authoring.spatial_path.drag=Some(Drag{session,revision,layer:layer.id.clone(),time,
                            part:hit.part,press:pos,scale,value:hit.value,original:track.clone(),preview:track.clone()});
                    }
                }
                egui::Event::PointerMoved(pos)=>{
                    if let Some(d)=self.authoring.spatial_path.drag.as_mut(){
                        let diff=(pos-d.press)/d.scale;
                        if diff.length_sq()<1e-6 {
                            // A click or a drag back to its starting point is
                            // not authorship of an otherwise implicit handle.
                            d.preview=d.original.clone();busy=true;continue;
                        }
                        let value=[d.value[0]+diff.x as f64,d.value[1]+diff.y as f64];
                        let mut changed=d.original.clone();
                        let updated=match d.part{
                            Part::Anchor=>{
                                if value.iter().any(|v|!v.is_finite()||v.abs()>1e9){Err(aetherflow_headless::error("SPATIAL_PATH_ERROR","Position","Invalid spatial key coordinate"))}
                                else{changed.keys.iter_mut().find(|k|k.time.compare(d.time).is_eq()).unwrap().value=serde_json::json!(value);Ok(())}
                            }
                            Part::Incoming=>path::set_handle(&mut changed,d.time,true,Some(value)),
                            Part::Outgoing=>path::set_handle(&mut changed,d.time,false,Some(value)),
                        };
                        if updated.is_ok(){d.preview=changed;}
                        busy=true;ctx.request_repaint();
                    }
                }
                egui::Event::PointerButton{button:egui::PointerButton::Primary,pressed:false,..}=>{
                    if let Some(d)=self.authoring.spatial_path.drag.take(){
                        busy=true;
                        if d.preview!=d.original{
                            self.apply(vec![Command::Track{layer:d.layer,value:d.preview}]);
                        }
                    }
                }
                egui::Event::WindowFocused(false)=>{self.authoring.spatial_path.drag=None;busy=true;}
                _=>{}
            }
        }
        busy
    }

    /// A combined visual trajectory of the two native scalar curves. The
    /// displayed anchors show which axis owns an authored key at that time.
    /// Do not expose spatial Bezier handles invented from temporal tangents.
    fn separated_path_overlay(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,doc:&Document,layer:&Layer,origin:egui::Pos2,scale:f32,canvas:Rect)->bool{
        let original=match path::editable_separated(doc,layer){
            Ok(p)=>p,
            Err(e)=>{
                self.authoring.spatial_path.split_drag=None;
                ui.painter().with_clip_rect(canvas).text(canvas.left_top()+egui::vec2(8.,28.),egui::Align2::LEFT_TOP,e.message,egui::FontId::proportional(11.),Color32::from_gray(170));
                return false;
            }
        };
        let session=self.session.session_id();let revision=self.session.revision();
        if self.authoring.spatial_path.split_drag.as_ref().is_some_and(|d|d.session!=session||d.revision!=revision||d.layer!=layer.id){
            self.authoring.spatial_path.split_drag=None;
            self.status="Separated Motion Path gesture expired because project changed".into();return false;
        }
        if self.authoring.spatial_path.split_drag.is_some()&&ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
            self.authoring.spatial_path.split_drag=None;return true;
        }
        let to_view=|p:[f64;2]|origin+egui::vec2(p[0] as f32,p[1] as f32)*scale;
        let preview=self.authoring.spatial_path.split_drag.as_ref().map(|d|&d.preview).unwrap_or(&original);
        let painter=ui.painter().with_clip_rect(canvas);
        let color=Color32::from_rgb(103,184,255);
        let caption=match preview.polylines(){
            Ok(lines)=>{
                for line in lines{
                    let points=line.into_iter().map(to_view).collect::<Vec<_>>();
                    if points.len()>1{painter.add(egui::Shape::line(points,egui::Stroke::new(1.5,color)));}
                }
                "Separated Position · square X/Y · horizontal X · vertical Y"
            }
            Err(_)=>"Separated Position · exact intermediate sample unavailable; authored anchors remain editable",
        };
        painter.text(canvas.left_top()+egui::vec2(8.,28.),egui::Align2::LEFT_TOP,caption,egui::FontId::proportional(11.),Color32::from_gray(170));
        let anchors=match preview.anchors(){Ok(a)=>a,Err(_)=>return false};
        let mut hits=Vec::new();
        for anchor in anchors{
            let point=to_view(anchor.value);
            let selected=path::AXES.iter().enumerate().any(|(axis,name)|anchor.owns[axis]&&self.selected_key(&layer.id,name,anchor.time));
            let extent=match anchor.owns{[true,true]=>egui::vec2(8.,8.),[true,false]=>egui::vec2(12.,5.),[false,true]=>egui::vec2(5.,12.),_=>continue};
            painter.rect_filled(Rect::from_center_size(point,extent),1.,if selected{Color32::WHITE}else{color});
            hits.push((anchor,point));
        }
        #[cfg(test)]
        ui.data_mut(|data|data.insert_temp(egui::Id::new("separated-path-test-hits"),hits.iter().map(|(anchor,p)|(anchor.time,anchor.owns,*p)).collect::<Vec<_>>()));
        let mut busy=self.authoring.spatial_path.split_drag.is_some();
        for event in ctx.input(|i|i.events.clone()){
            match event{
                egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:true,modifiers}
                    if canvas.contains(pos)&&ctx.layer_id_at(pos)==Some(ui.layer_id())&&self.authoring.spatial_path.split_drag.is_none()=>{
                    if let Some((anchor,_))=hits.iter().filter(|(_,p)|p.distance(pos)<=8.).min_by(|a,b|a.1.distance_sq(pos).total_cmp(&b.1.distance_sq(pos))).copied(){
                        let mut first=true;
                        for (axis,name) in path::AXES.iter().enumerate(){
                            if !anchor.owns[axis]{continue;}
                            if modifiers.command||modifiers.shift{
                                self.select_key(&layer.id,name,anchor.time,modifiers);
                            }else if first {
                                self.select_key(&layer.id,name,anchor.time,egui::Modifiers::NONE);
                            }else if !self.selected_key(&layer.id,name,anchor.time){
                                self.select_key(&layer.id,name,anchor.time,egui::Modifiers{shift:true,..Default::default()});
                            }
                            first=false;
                        }
                        busy=true;
                        if modifiers.command||modifiers.shift{continue;}
                        if self.session.revision()!=revision||self.session.session_id()!=session{continue;}
                        self.playing=false;
                        self.authoring.spatial_path.split_drag=Some(SplitDrag{session,revision,layer:layer.id.clone(),time:anchor.time,
                            press:pos,scale,value:anchor.value,original:original.clone(),preview:original.clone()});
                    }
                }
                egui::Event::PointerMoved(pos)=>{
                    if let Some(d)=self.authoring.spatial_path.split_drag.as_mut(){
                        let diff=(pos-d.press)/d.scale;
                        let mut next=d.original.clone();
                        if diff.length_sq()<1e-6{d.preview=next;busy=true;continue;}
                        let value=[d.value[0]+diff.x as f64,d.value[1]+diff.y as f64];
                        if next.move_anchor(d.time,value).is_ok(){d.preview=next;}
                        busy=true;ctx.request_repaint();
                    }
                }
                egui::Event::PointerButton{button:egui::PointerButton::Primary,pressed:false,..}=>{
                    if let Some(d)=self.authoring.spatial_path.split_drag.take(){
                        busy=true;
                        let changed=d.preview.changed_tracks(&d.original);
                        if !changed.is_empty(){
                            self.apply(changed.into_iter().map(|value|Command::Track{layer:d.layer.clone(),value}).collect());
                        }
                    }
                }
                egui::Event::WindowFocused(false)=>{self.authoring.spatial_path.split_drag=None;busy=true;}
                _=>{}
            }
        }
        busy
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn native_motion_path_pointer_handle_edit_and_key_copy_retime(){
        let mut doc=editor::blank();
        let l=&mut doc.composition_mut().layers[0];l.position=[20.,80.];l.transform=Default::default();
        let id=l.id.clone();l.tracks=vec![Track{property:"position".into(),interpolation:"linear".into(),keys:vec![
            aetherflow_headless::document::Key{time:Time::new(0,1).unwrap(),value:serde_json::json!([20.,80.]),tangents:None},
            aetherflow_headless::document::Key{time:Time::new(1,1).unwrap(),value:serde_json::json!([100.,80.]),tangents:None}
        ]}];
        editor::feature(&mut doc,"transform-2d.v1");doc.validate().unwrap();
        let (tx,_)=std::sync::mpsc::sync_channel(1);let (_,rx)=std::sync::mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.show_splash=false;s.session=Session::new(doc.clone()).unwrap();s.selected=id.clone();s.sync_fields();
        s.authoring.spatial_path.enabled=true;s.alpha.tool=alpha::Tool::Select;
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(600.,400.))),events,..Default::default()},|ui|{
                let clip=Rect::from_min_size(egui::pos2(10.,10.),egui::vec2(400.,300.));
                ui.allocate_rect(clip,egui::Sense::click_and_drag());
                let d=s.session.snapshot().document;
                s.spatial_path_overlay(ui,&ctx,&d,egui::pos2(10.,10.),1.,clip);
            });out.textures_delta.clear();
        };
        let hit=|part:Part|{
            ctx.data(|d|d.get_temp::<Vec<(usize,Part,egui::Pos2)>>(egui::Id::new("spatial-path-test-hits"))).unwrap().into_iter().find(|(i,p,_)|*i==0&&*p==part).unwrap().2
        };
        let pointer=|p,pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(&mut s,vec![]);
        let anchor=hit(Part::Anchor);
        draw(&mut s,vec![egui::Event::PointerMoved(anchor),pointer(anchor,true)]);
        draw(&mut s,vec![pointer(anchor,false)]);draw(&mut s,vec![]);
        assert!(s.selected_key(&id,"position",Time::new(0,1).unwrap()));
        let ghost=hit(Part::Outgoing);let dragged=ghost+egui::vec2(-12.,-60.);
        draw(&mut s,vec![egui::Event::PointerMoved(ghost),pointer(ghost,true)]);
        draw(&mut s,vec![egui::Event::PointerMoved(dragged)]);
        assert_eq!(s.session.snapshot().document,doc,"gesture preview must not publish partial tracks");
        draw(&mut s,vec![pointer(dragged,false)]);
        let edited=s.session.snapshot().document;
        let key=&edited.composition().layers[0].tracks[0].keys[0];
        let out=path::spatial(key).outgoing.unwrap();assert!((out[1]+60.).abs()<1e-5);
        assert!(edited.required_features.iter().any(|f|f==path::FEATURE));
        s.history(false);assert_eq!(s.session.snapshot().document,doc);
        s.history(true);assert_eq!(s.session.snapshot().document,edited);
        // Retime and clipboard both retain the independent spatial offset.
        s.select_key(&id,"position",Time::new(0,1).unwrap(),egui::Modifiers::NONE);
        s.shift_selected_keys(2,None);
        let shifted=s.session.snapshot().document;
        let k=shifted.composition().layers[0].tracks[0].keys.iter().find(|k|k.time.compare(Time::new(2,24).unwrap()).is_eq()).unwrap();
        assert_eq!(path::spatial(k).outgoing,Some(out));
        s.select_key(&id,"position",Time::new(2,24).unwrap(),egui::Modifiers::NONE);
        assert!(s.copy_keyframes());s.frame=8;s.paste_keyframes();
        let pasted=s.session.snapshot().document;
        let k=pasted.composition().layers[0].tracks[0].keys.iter().find(|k|k.time.compare(Time::new(8,24).unwrap()).is_eq()).unwrap();
        assert_eq!(path::spatial(k).outgoing,Some(out));
        let restored=Document::parse(&pasted.serialize().unwrap()).unwrap();assert_eq!(pasted,restored);
    }
    #[test]
    fn native_separated_path_pointer_drag_updates_only_owned_axis_keys_and_shared_atomically(){
        let mut doc=editor::blank();
        let l=&mut doc.composition_mut().layers[0];l.position=[20.,80.];l.transform=Default::default();let id=l.id.clone();
        let key=|num,den,value|aetherflow_headless::document::Key{time:Time::new(num,den).unwrap(),value:serde_json::json!(value),tangents:None};
        l.tracks=vec![
            Track{property:"positionX".into(),interpolation:"smooth".into(),keys:vec![key(0,1,20.),key(1,3,120.),key(2,1,220.)]},
            Track{property:"positionY".into(),interpolation:"linear".into(),keys:vec![key(0,1,80.),key(5,7,180.),key(2,1,240.)]},
        ];
        for f in ["transform-2d.v1","eased-tracks.v1","separate-dimensions.v1"]{editor::feature(&mut doc,f);}doc.validate().unwrap();
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.show_splash=false;s.session=Session::new(doc.clone()).unwrap();s.selected=id.clone();s.sync_fields();
        s.authoring.spatial_path.enabled=true;s.alpha.tool=alpha::Tool::Select;
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(600.,400.))),events,..Default::default()},|ui|{
                let clip=Rect::from_min_size(egui::pos2(10.,10.),egui::vec2(400.,300.));
                ui.allocate_rect(clip,egui::Sense::click_and_drag());
                let d=s.session.snapshot().document;
                s.spatial_path_overlay(ui,&ctx,&d,egui::pos2(10.,10.),1.,clip);
            });out.textures_delta.clear();
        };
        let hit=|t:Time,owns:[bool;2]|{
            ctx.data(|d|d.get_temp::<Vec<(Time,[bool;2],egui::Pos2)>>(egui::Id::new("separated-path-test-hits"))).unwrap().into_iter().find(|(time,axes,_)|time.compare(t).is_eq()&&*axes==owns).unwrap().2
        };
        let pointer=|p,pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(&mut s,vec![]);
        assert_eq!(s.session.snapshot().document,doc,"showing split trajectory is not an edit");
        let t=Time::new(1,3).unwrap();let start=hit(t,[true,false]);let end=start+egui::vec2(30.,50.);
        draw(&mut s,vec![egui::Event::PointerMoved(start),pointer(start,true)]);
        draw(&mut s,vec![egui::Event::PointerMoved(end)]);
        assert_eq!(s.session.snapshot().document,doc,"split gesture remains private preview");
        draw(&mut s,vec![pointer(end,false)]);draw(&mut s,vec![]);
        let after_x=s.session.snapshot().document;
        let a=&after_x.composition().layers[0];let old=&doc.composition().layers[0];
        let x=a.tracks.iter().find(|tr|tr.property=="positionX").unwrap();let y=a.tracks.iter().find(|tr|tr.property=="positionY").unwrap();
        assert_eq!(x.keys[1].value,serde_json::json!(150.));assert_eq!(y,&old.tracks[1]);
        assert_eq!(x.keys.iter().map(|k|k.time).collect::<Vec<_>>(),old.tracks[0].keys.iter().map(|k|k.time).collect::<Vec<_>>());
        assert!(s.selected_key(&id,"positionX",t));
        let yt=Time::new(5,7).unwrap();let ystart=hit(yt,[false,true]);let yend=ystart+egui::vec2(-40.,20.);
        draw(&mut s,vec![egui::Event::PointerMoved(ystart),pointer(ystart,true)]);
        draw(&mut s,vec![egui::Event::PointerMoved(yend)]);draw(&mut s,vec![pointer(yend,false)]);draw(&mut s,vec![]);
        let after_y=s.session.snapshot().document;
        let ay=&after_y.composition().layers[0];
        assert_eq!(ay.tracks.iter().find(|tr|tr.property=="positionX").unwrap(),x);
        assert_eq!(ay.tracks.iter().find(|tr|tr.property=="positionY").unwrap().keys[1].value,serde_json::json!(200.));
        let shared=Time::new(2,1).unwrap();let start=hit(shared,[true,true]);let end=start+egui::vec2(15.,-25.);
        let revision=s.session.revision();
        draw(&mut s,vec![egui::Event::PointerMoved(start),pointer(start,true)]);
        draw(&mut s,vec![egui::Event::PointerMoved(end)]);draw(&mut s,vec![pointer(end,false)]);
        let edited=s.session.snapshot().document;
        let el=&edited.composition().layers[0];
        assert_eq!(s.session.revision(),revision+1,"shared-time pair commits once");
        assert_eq!(el.tracks.iter().find(|tr|tr.property=="positionX").unwrap().keys[2].value,serde_json::json!(235.));
        assert_eq!(el.tracks.iter().find(|tr|tr.property=="positionY").unwrap().keys[2].value,serde_json::json!(215.));
        assert!(el.tracks.iter().all(|tr|tr.property!="position"));
        assert_eq!(el.source,old.source);
        s.history(false);assert_eq!(s.session.snapshot().document,after_y);
        s.history(true);assert_eq!(s.session.snapshot().document,edited);
        assert_eq!(Document::parse(&edited.serialize().unwrap()).unwrap(),edited);
        draw(&mut s,vec![]);
        let start=hit(shared,[true,true]);
        draw(&mut s,vec![egui::Event::PointerMoved(start),pointer(start,true)]);
        draw(&mut s,vec![egui::Event::PointerMoved(start+egui::vec2(20.,20.))]);
        draw(&mut s,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
        draw(&mut s,vec![pointer(start,false)]);
        assert_eq!(s.session.snapshot().document,edited,"Escape cancels split drag");
    }

}
