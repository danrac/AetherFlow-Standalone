//! Real local Bezier editing in Workflow Inspector. Draft pointer edits are
//! transient and become one native graph change only on release.
use aetherflow_headless::curve_profile_workflow::{Spec,MAX_KNOTS};
use crate::egui::{self,Color32,Pos2,Rect,Stroke,Vec2};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Part{Anchor,Incoming,Outgoing}
#[derive(Clone)]
struct Drag{base:Spec,value:Spec,knot:usize,part:Part,origin:Pos2,scale:f32,press:Pos2,revision:u64}
#[derive(Clone)]
struct View{center:[f64;2],span:f64,selected:Option<usize>,drag:Option<Drag>}
impl View{
 fn fit(s:&Spec)->Self{
  let mut lo=[f64::INFINITY;2];let mut hi=[f64::NEG_INFINITY;2];
  for k in &s.knots{for p in [k.anchor,plus(k.anchor,k.incoming),plus(k.anchor,k.outgoing)]{for i in 0..2{lo[i]=lo[i].min(p[i]);hi[i]=hi[i].max(p[i]);}}}
  Self{center:std::array::from_fn(|i|(lo[i]+hi[i])*0.5),span:(hi[0]-lo[0]).max(hi[1]-lo[1]).max(20.)*1.25,selected:None,drag:None}
 }
}
fn plus(a:[f64;2],b:[f64;2])->[f64;2]{[a[0]+b[0],a[1]+b[1]]}
fn screen(p:[f64;2],origin:Pos2,scale:f32)->Pos2{origin+Vec2::new(p[0]as f32*scale,-p[1]as f32*scale)}
fn local(p:Pos2,origin:Pos2,scale:f32)->[f64;2]{let d=(p-origin)/scale;[d.x as f64,-d.y as f64]}
fn point(s:&Spec,i:usize,part:Part)->[f64;2]{let k=&s.knots[i];match part{Part::Anchor=>k.anchor,Part::Incoming=>plus(k.anchor,k.incoming),Part::Outgoing=>plus(k.anchor,k.outgoing)}}
fn cubic(s:&Spec,i:usize)->[[f64;2];4]{let j=(i+1)%s.knots.len();[point(s,i,Part::Anchor),point(s,i,Part::Outgoing),point(s,j,Part::Incoming),point(s,j,Part::Anchor)]}
fn bezier(c:[[f64;2];4],t:f64)->[f64;2]{let u=1.-t;std::array::from_fn(|i|u*u*u*c[0][i]+3.*u*u*t*c[1][i]+3.*u*t*t*c[2][i]+t*t*t*c[3][i])}
fn segments(s:&Spec)->usize{if s.closed{s.knots.len()}else{s.knots.len().saturating_sub(1)}}
fn nearest(s:&Spec,p:Pos2,origin:Pos2,scale:f32)->Option<(usize,Part)>{
 // Anchor wins an exact collapsed-handle tie; visible separated handles
 // independently select by proximity.
 let mut best=None;let mut distance=9.;
 for i in 0..s.knots.len(){for part in [Part::Anchor,Part::Incoming,Part::Outgoing]{
  let d=screen(point(s,i,part),origin,scale).distance(p);if d<distance{distance=d;best=Some((i,part));}
 }}best
}
fn update(d:&mut Drag,p:Pos2){
 let delta=local(p,d.press,d.scale);let k=&d.base.knots[d.knot];let n=&mut d.value.knots[d.knot];
 let bounded=|v:[f64;2]|v.map(|x|x.clamp(-2000.,2000.));
 match d.part{Part::Anchor=>n.anchor=bounded(plus(k.anchor,delta)),Part::Incoming=>n.incoming=plus(k.incoming,delta),Part::Outgoing=>n.outgoing=plus(k.outgoing,delta)}
}
/// Read only the exact held Inspector draft for this authored curve/revision.
pub(super) fn active_draft(ctx:&egui::Context,id:egui::Id,revision:u64,authored:&Spec)->Option<Spec>{
 if !ctx.input(|i|i.focused&&i.pointer.primary_down()&&!i.key_pressed(egui::Key::Escape)){return None;}
 let view=ctx.data(|d|d.get_temp::<View>(id.with("curve-profile-editor-view")))?;
 let drag=view.drag?;
 (drag.revision==revision&&&drag.base==authored).then_some(drag.value)
}
/// Used by actual selected native node Inspector. Returns a validation error
/// instead of changing an invalid authored curve. The parent Workflow commit
/// performs native downstream validation as well.
pub(super) fn show(ui:&mut egui::Ui,id:egui::Id,revision:u64,spec:&mut Spec)->Option<String>{
 let key=id.with("curve-profile-editor-view");
 let mut view=ui.ctx().data_mut(|d|d.get_temp::<View>(key)).unwrap_or_else(||View::fit(spec));
 if view.selected.is_some_and(|i|i>=spec.knots.len()){view.selected=None;}
 if view.drag.as_ref().is_some_and(|d|d.revision!=revision||d.base!=*spec)||ui.input(|i|!i.focused||i.key_pressed(egui::Key::Escape)){view.drag=None;}
 let mut error=None;
 ui.strong("2D Curve Profile").on_hover_text("Drag square anchors or orange tangent endpoints. Double-click the curve to split it; local scene pixels. Closed simple Profile required for solid output. For Edge Bevel use an open monotone section (outward or inward), not a whole opened circle.");
 ui.horizontal(|ui|{
  if ui.small_button("Fit").clicked(){view=View::fit(spec);}
  let mut closed=spec.closed;if ui.checkbox(&mut closed,"Closed").changed(){let mut c=spec.clone();c.closed=closed;match c.check(){Ok(())=>*spec=c,Err(e)=>error=Some(e)}}

 });
 if ui.small_button("Bevel cross-section").on_hover_text("Replace the current curve with an editable open quarter-arc for Edge Bevel (Resolution 2–5).").clicked(){
  let mut c=Spec::default();c.closed=false;c.knots.truncate(2);
  match c.check(){Ok(())=>{*spec=c;view=View::fit(spec);},Err(e)=>error=Some(e)}
 }

 let size=Vec2::new(ui.available_width().max(48.),220.);
 let(rect,response)=ui.allocate_exact_size(size,egui::Sense::click_and_drag());
 if !ui.input(|i|i.pointer.primary_down())&&!response.drag_stopped_by(egui::PointerButton::Primary){view.drag=None;}
 let scale=(rect.width().min(rect.height())/view.span as f32).max(0.001);
 let origin=rect.center()-Vec2::new(view.center[0]as f32*scale,-view.center[1]as f32*scale);
 let p=ui.painter_at(rect);
 p.rect_filled(rect,4.,Color32::from_rgb(24,27,35));
 let grid=10f32.powf((36./scale).log10().round())*scale;
 if grid>=8.&&grid.is_finite(){
  let first_x=rect.left()+(origin.x-rect.left()).rem_euclid(grid);let first_y=rect.top()+(origin.y-rect.top()).rem_euclid(grid);
  for i in 0..150 {let x=first_x+i as f32*grid;if x>rect.right(){break}p.line_segment([Pos2::new(x,rect.top()),Pos2::new(x,rect.bottom())],Stroke::new(1.,Color32::from_gray(40)));}
  for i in 0..150 {let y=first_y+i as f32*grid;if y>rect.bottom(){break}p.line_segment([Pos2::new(rect.left(),y),Pos2::new(rect.right(),y)],Stroke::new(1.,Color32::from_gray(40)));}
 }
 if (rect.left()..=rect.right()).contains(&origin.x){p.line_segment([Pos2::new(origin.x,rect.top()),Pos2::new(origin.x,rect.bottom())],Stroke::new(1.,Color32::from_gray(65)));}
 if (rect.top()..=rect.bottom()).contains(&origin.y){p.line_segment([Pos2::new(rect.left(),origin.y),Pos2::new(rect.right(),origin.y)],Stroke::new(1.,Color32::from_gray(65)));}
 if response.drag_started_by(egui::PointerButton::Primary){
  if let Some(press)=ui.input(|i|i.pointer.press_origin()){if let Some((knot,part))=nearest(spec,press,origin,scale){
   view.selected=Some(knot);view.drag=Some(Drag{base:spec.clone(),value:spec.clone(),knot,part,origin,scale,press,revision});
  }}
 }
 if response.clicked(){if let Some(pos)=response.interact_pointer_pos(){view.selected=nearest(spec,pos,origin,scale).map(|(i,_)|i);}}
 if response.double_clicked(){if let Some(pos)=response.interact_pointer_pos(){
  let mut best=None;let mut dist=12.;
  for i in 0..segments(spec){for j in 1..64{let t=j as f64/64.;let d=screen(bezier(cubic(spec,i),t),origin,scale).distance(pos);if d<dist{dist=d;best=Some((i,t));}}}
  if let Some((i,t))=best{let mut c=spec.clone();if c.split(i,t){match c.check(){Ok(())=>{*spec=c;view.selected=Some(i+1);},Err(e)=>error=Some(e)}}}
 }}
 if let Some(d)=&mut view.drag{if let Some(pos)=ui.input(|i|i.pointer.interact_pos()){update(d,pos);}ui.ctx().request_repaint();}
 if response.drag_stopped_by(egui::PointerButton::Primary){if let Some(d)=view.drag.take(){if d.revision==revision&&d.base==*spec{match d.value.check(){Ok(())=>*spec=d.value,Err(e)=>error=Some(e)}}}}
 let (shown,origin,scale)=view.drag.as_ref().map_or((&*spec,origin,scale),|d|(&d.value,d.origin,d.scale));
 for i in 0..segments(shown){p.add(egui::epaint::CubicBezierShape::from_points_stroke(cubic(shown,i).map(|x|screen(x,origin,scale)),false,Color32::TRANSPARENT,Stroke::new(2.,Color32::from_rgb(117,213,226))));}
 for (i,k) in shown.knots.iter().enumerate(){
  let a=screen(k.anchor,origin,scale);let selected=view.selected==Some(i);
  for part in [Part::Incoming,Part::Outgoing] {let h=screen(point(shown,i,part),origin,scale);p.line_segment([a,h],Stroke::new(1.,Color32::from_gray(125)));p.circle_filled(h,3.,Color32::from_rgb(231,176,111));}
  p.rect_filled(Rect::from_center_size(a,Vec2::splat(if selected{9.}else{7.})),1.,if selected{Color32::WHITE}else{Color32::from_rgb(117,213,226)});
 }
 #[cfg(test)] ui.ctx().data_mut(|d|d.insert_temp(id.with("curve-profile-test"),(rect,shown.knots.iter().enumerate().map(|(i,_)|[screen(point(shown,i,Part::Anchor),origin,scale),screen(point(shown,i,Part::Incoming),origin,scale),screen(point(shown,i,Part::Outgoing),origin,scale)]).collect::<Vec<_>>())));
 ui.horizontal(|ui|{
  let i=view.selected.unwrap_or(0).min(spec.knots.len().saturating_sub(1));let can_split=spec.knots.len()<MAX_KNOTS&&i<segments(spec);
  if ui.add_enabled(can_split,egui::Button::new("Add point")).clicked(){let mut c=spec.clone();if c.split(i,0.5){match c.check(){Ok(())=>{*spec=c;view.selected=Some(i+1);},Err(e)=>error=Some(e)}}}
  let min=if spec.closed{3}else{2};
  if ui.add_enabled(view.selected.is_some()&&spec.knots.len()>min,egui::Button::new("Delete point")).clicked(){let mut c=spec.clone();c.knots.remove(i);match c.check(){Ok(())=>{*spec=c;view.selected=None;},Err(e)=>error=Some(e)}}
 });
 if let Some(i)=view.selected.filter(|i|*i<spec.knots.len()){
  let k=&spec.knots[i];let length=|p:[f64;2]|p[0].hypot(p[1]);
  ui.small(format!("Point {} · X {:.1}  Y {:.1}  In {:.1}  Out {:.1}",i+1,k.anchor[0],k.anchor[1],length(k.incoming),length(k.outgoing)));
  if ui.small_button("Restore independent handles").clicked(){let mut c=spec.clone();c.knots[i].incoming=[-15.,0.];c.knots[i].outgoing=[15.,0.];match c.check(){Ok(())=>*spec=c,Err(e)=>error=Some(e)}}
 }
 if let Some(message)=&error{ui.colored_label(Color32::from_rgb(235,170,100),message);}
 ui.ctx().data_mut(|d|d.insert_temp(key,view));error
}
