//! Native 2D layer alignment. Positions are authored through the existing
//! property/track commands at the playhead; all selected layers are planned
//! and validated before a single history transaction. No pixel/alpha bake.
use super::*;
use aetherflow_headless::{evaluate,parenting,shape_contents};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub(super) enum Reference{
    #[default]
    Composition,
    Selection,
}
impl Reference{
    fn label(self)->&'static str{match self{Self::Composition=>"Composition",Self::Selection=>"Selected Layers"}}
}
#[derive(Debug,Default)]
pub(super) struct State{reference:Reference}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Action{Left,HorizontalCenter,Right,Top,VerticalCenter,Bottom}
impl Action{
    fn axis(self)->usize{match self{Self::Left|Self::HorizontalCenter|Self::Right=>0,_=>1}}
    fn fraction(self)->f64{match self{Self::Left|Self::Top=>0.,Self::HorizontalCenter|Self::VerticalCenter=>0.5,_=>1.}}
    fn label(self)->&'static str{match self{Self::Left=>"Left",Self::HorizontalCenter=>"H Center",Self::Right=>"Right",Self::Top=>"Top",Self::VerticalCenter=>"V Center",Self::Bottom=>"Bottom"}}
    fn tooltip(self)->&'static str{match self{
        Self::Left=>"Align left edges",Self::HorizontalCenter=>"Align horizontal centers",Self::Right=>"Align right edges",
        Self::Top=>"Align top edges",Self::VerticalCenter=>"Align vertical centers",Self::Bottom=>"Align bottom edges",
    }}
}
#[derive(Clone,Copy,Debug)]
struct Bounds{min:[f64;2],max:[f64;2]}
impl Bounds{
    fn union(self,b:Self)->Self{Self{min:[self.min[0].min(b.min[0]),self.min[1].min(b.min[1])],max:[self.max[0].max(b.max[0]),self.max[1].max(b.max[1])]}}
    fn coordinate(self,action:Action)->f64{let i=action.axis();self.min[i]+(self.max[i]-self.min[i])*action.fraction()}
}
fn layer<'a>(doc:&'a Document,id:&str)->Result<&'a Layer,String>{
    doc.composition().layers.iter().find(|l|l.id==id).ok_or_else(||"Selected layer no longer exists".into())
}
fn position_driven(l:&Layer)->bool{
    ["positionX","positionY"].iter().any(|p|l.expressions.get(*p).is_some_and(|e|e.enabled))
        ||l.animation_nodes.iter().any(|m|m.target==aetherflow_headless::animation_nodes::Target::Position)
}
/// Whole-selection admission: never silently move a subset of a mixed
/// selection. A selected 3D object needs a distinct projected alignment tool.
fn eligibility(doc:&Document,ids:&BTreeSet<String>,reference:Reference)->Result<(),String>{
    if ids.is_empty(){return Err("Select one or more 2D visual layers.".into());}
    if reference==Reference::Selection&&ids.len()<2{return Err("Select at least two layers to align to their combined bounds.".into());}
    for id in ids{
        let l=layer(doc,id)?;
        if l.scene_3d||l.camera.is_some()||l.light.is_some()||l.kind!="solid"||workspace::is_audio(doc,l){
            return Err(format!("{}: Alignment currently supports 2D visual layers only.",l.name));
        }
        if !l.modifiers.is_empty()||aetherflow_headless::mograph::source(l).is_some()||position_driven(l)||l.render_time.is_some(){
            return Err(format!("{}: Position is driven by a modifier, expression, or animation node. Align its authored source/driver instead.",l.name));
        }
        // A modifier-driven ancestor can change the rendered parent matrix
        // outside authored layer evaluation. Do not guess that dependency.
        let mut cursor=id.clone();
        for _ in 0..32{
            let Some(parent)=parenting::link(doc,&cursor).and_then(|l|l.parent)else{break;};
            let p=layer(doc,&parent)?;
            if !p.modifiers.is_empty()||aetherflow_headless::mograph::source(p).is_some()||p.render_time.is_some(){
                return Err(format!("{}: Its parent {} has a driven transform.",l.name,p.name));
            }
            cursor=parent;
        }
    }
    Ok(())
}
/// Native local drawable bounds (including editable Shape style and dynamic
/// text layout), transformed through anchor, scale, rotation and complete
/// parent matrix into a composition-space bounding box. Effects, masks,
/// transparent pixels and shadow extents are not part of layer alignment.
fn world_bounds(doc:&Document,l:&Layer,time:Time)->Result<Bounds,String>{
    let Some((lo,hi))=shape_contents::layer_bounds(doc,l,time).map_err(|e|e.to_string())? else{
        return Err(format!("{} has no drawable bounds.",l.name));
    };
    let m=parenting::world(doc,l,time).map_err(|e|e.to_string())?;
    let mut min=[f64::INFINITY;2];let mut max=[f64::NEG_INFINITY;2];
    for point in [[lo[0],lo[1]],[hi[0],lo[1]],[lo[0],hi[1]],[hi[0],hi[1]]]{
        let p=parenting::point(m,point);
        for a in 0..2{min[a]=min[a].min(p[a]);max[a]=max[a].max(p[a]);}
    }
    if !(0..2).all(|a|min[a].is_finite()&&max[a].is_finite()&&max[a]>=min[a])||min==max{
        return Err(format!("{} has invalid or empty alignment bounds.",l.name));
    }
    Ok(Bounds{min,max})
}
fn nearest_selected_parent(doc:&Document,id:&str,deltas:&BTreeMap<String,[f64;2]>)->Result<[f64;2],String>{
    let mut cursor=id.to_owned();
    for _ in 0..32{
        let Some(parent)=parenting::link(doc,&cursor).and_then(|link|link.parent)else{return Ok([0.;2]);};
        if let Some(d)=deltas.get(&parent){return Ok(*d);}
        cursor=parent;
    }
    Err("Parent hierarchy exceeds the supported depth.".into())
}
/// Existing Position and Channels authoring commands preserve key times,
/// interpolation, per-key handles and split dimensions. Do not touch an
/// unchanged separated scalar or create a redundant key on it.
fn position_commands(l:&Layer,prior:[f64;2],target:[f64;2],time:Time)->Vec<Command>{
    let changed=[(prior[0]-target[0]).abs()>1e-10,(prior[1]-target[1]).abs()>1e-10];
    if !changed[0]&&!changed[1]{return Vec::new();}
    if l.tracks.iter().any(|t|matches!(t.property.as_str(),"positionX"|"positionY")){
        ["positionX","positionY"].into_iter().enumerate().filter(|(i,_)|changed[*i])
            .map(|(i,p)|editor::property(l,p,serde_json::json!(target[i]),time,false)).collect()
    }else{
        let mut value=serde_json::json!(target);
        // Combined positions still carry both axes in one key. When editing
        // an existing key, retain the exact authored JSON representation on
        // its untouched coordinate (not merely an equal evaluated float).
        if let Some(key)=l.tracks.iter().find(|t|t.property=="position").and_then(|t|t.keys.iter().find(|k|k.time.compare(time).is_eq())){
            for i in 0..2{if !changed[i]{value[i]=key.value[i].clone();}}
        }
        vec![editor::property(l,"position",value,time,false)]
    }
}
fn plan(doc:&Document,ids:&BTreeSet<String>,time:Time,reference:Reference,action:Action)->Result<Vec<Command>,String>{
    eligibility(doc,ids,reference)?;
    let mut bounds=BTreeMap::new();
    for id in ids{bounds.insert(id.clone(),world_bounds(doc,layer(doc,id)?,time)?);}
    let target=match reference{
        Reference::Composition=>Bounds{min:[0.;2],max:[doc.composition().width as f64,doc.composition().height as f64]},
        Reference::Selection=>bounds.values().copied().reduce(Bounds::union).ok_or("No selected layer bounds")?,
    }.coordinate(action);
    let axis=action.axis();
    let deltas=bounds.iter().map(|(id,b)|{
        let mut delta=[0.;2];delta[axis]=target-b.coordinate(action);(id.clone(),delta)
    }).collect::<BTreeMap<_,_>>();
    let mut commands=Vec::new();
    for id in ids{
        let l=layer(doc,id)?;
        let parent_delta=nearest_selected_parent(doc,id,&deltas)?;
        // Only the nearest selected ancestor's final world displacement is
        // inherited; intermediate unselected links preserve that translation.
        // Convert residual world displacement into local Position via the
        // inverse *linear* part of the existing parent correction.
        let desired=deltas[id];
        let residual=[desired[0]-parent_delta[0],desired[1]-parent_delta[1]];
        let inverse=parenting::inverse(parenting::correction(doc,l,time).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        let local=[inverse[0]*residual[0]+inverse[2]*residual[1],inverse[1]*residual[0]+inverse[3]*residual[1]];
        let (prior,_)=evaluate::layer_values(l,time).map_err(|e|e.to_string())?;
        let target=[prior[0]+local[0],prior[1]+local[1]];
        commands.extend(position_commands(l,prior,target,time));
    }
    if commands.is_empty(){return Ok(commands);}
    // Run the exact native property transaction on a disposable document
    // before authoring. This also checks key validity and parent hierarchy
    // semantics; any unexpected evaluator mismatch refuses the whole edit.
    let mut probe=Session::new(doc.clone()).map_err(|e|e.to_string())?;
    probe.apply(probe.revision(),&commands).map_err(|e|e.to_string())?;
    for id in ids{
        let b=world_bounds(probe.document(),layer(probe.document(),id)?,time)?;
        let old=bounds[id];
        let tolerance=1e-7*(1.+old.min.iter().chain(old.max.iter()).fold(target.abs(),|a,v|a.max(v.abs())));
        if (b.coordinate(action)-target).abs()>tolerance
            ||(b.min[1-axis]-old.min[1-axis]).abs()>tolerance||(b.max[1-axis]-old.max[1-axis]).abs()>tolerance
            ||((b.max[axis]-b.min[axis])-(old.max[axis]-old.min[axis])).abs()>tolerance{
            return Err("Alignment would change the layer's existing transform or miss its target; no layers were changed.".into());
        }
    }
    Ok(commands)
}

impl Studio{
    fn align_selected_layers(&mut self,action:Action){
        if !self.flush_fields(){return;}
        let doc=self.session.snapshot().document;let ids=self.selected_ids();let time=self.time();
        match plan(&doc,&ids,time,self.alignment.reference,action){
            Ok(commands) if commands.is_empty()=>self.status="Selected layer bounds are already aligned.".into(),
            Ok(commands)=>self.apply(commands),
            Err(message)=>self.status=message,
        }
    }
    pub(super) fn alignment_panel(&mut self,ui:&mut egui::Ui){
        let ids=self.selected_ids();
        ui.horizontal_wrapped(|ui|{
            ui.label("Align to");
            egui::ComboBox::from_id_salt("alignment-reference")
                .selected_text(self.alignment.reference.label())
                .show_ui(ui,|ui|{
                    ui.selectable_value(&mut self.alignment.reference,Reference::Composition,Reference::Composition.label());
                    ui.selectable_value(&mut self.alignment.reference,Reference::Selection,Reference::Selection.label());
                });
        });
        let doc=self.session.document();
        let enabled=eligibility(doc,&ids,self.alignment.reference);
        if let Err(message)=&enabled{ui.weak(message);}
        else{ui.small(format!("{} selected layer{}",ids.len(),if ids.len()==1{""}else{"s"}));}
        for row in [[Action::Left,Action::HorizontalCenter,Action::Right],[Action::Top,Action::VerticalCenter,Action::Bottom]]{
            ui.horizontal_wrapped(|ui|{
                for action in row{
                    let response=ui.add_enabled(enabled.is_ok(),egui::Button::new(action.label()))
                        .on_hover_text(format!("{} · Position at playhead",action.tooltip()));
                    #[cfg(test)]
                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("alignment-button",action.label())),(response.rect,enabled.is_ok())));
                    if response.clicked(){self.align_selected_layers(action);}
                }
            });
        }
        ui.weak("2D layer bounds · before effects and masks. Animated Position is edited at the playhead.");
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use aetherflow_headless::document::{TemporalTangents,TemporalMode};
    fn t()->Time{Time::new(3,2).unwrap()}
    fn ids(values:&[&str])->BTreeSet<String>{values.iter().map(|s|s.to_string()).collect()}
    fn fixture()->Document{
        let mut d=editor::demo();
        for l in &mut d.composition_mut().layers{l.tracks.clear();}
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-blue").unwrap();
        l.size=[180.,110.];l.position=[110.,80.];l.transform.anchor=[30.,25.];l.transform.rotation=23.;l.transform.scale=[1.1,0.8];
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-red").unwrap();
        l.size=[120.,90.];l.position=[270.,180.];l.transform.anchor=[40.,30.];l.transform.rotation=-37.;l.transform.scale=[0.8,1.3];
        editor::feature(&mut d,"transform-2d.v1");d.validate().unwrap();d
    }
    fn near(a:f64,b:f64){assert!((a-b).abs()<1e-6,"{a} != {b}");}
    fn applied(doc:&Document,ids:&BTreeSet<String>,reference:Reference,action:Action)->Session{
        let commands=plan(doc,ids,t(),reference,action).unwrap();assert!(!commands.is_empty());
        let mut s=Session::new(doc.clone()).unwrap();s.apply(s.revision(),&commands).unwrap();s
    }
    #[test]
    fn all_six_composition_and_selection_alignment_preserve_transforms_and_undo(){
        let d=fixture();let selected=ids(&["solid-blue","solid-red"]);
        for reference in [Reference::Composition,Reference::Selection]{
            for action in [Action::Left,Action::HorizontalCenter,Action::Right,Action::Top,Action::VerticalCenter,Action::Bottom]{
                let old=selected.iter().map(|id|world_bounds(&d,layer(&d,id).unwrap(),t()).unwrap()).reduce(Bounds::union).unwrap();
                let target=match reference{Reference::Composition=>Bounds{min:[0.;2],max:[d.composition().width as f64,d.composition().height as f64]},Reference::Selection=>old}.coordinate(action);
                let mut s=applied(&d,&selected,reference,action);
                let changed=s.document();
                for id in &selected{
                    let l=layer(changed,id).unwrap();let before=layer(&d,id).unwrap();
                    let a=world_bounds(&d,before,t()).unwrap();let b=world_bounds(changed,l,t()).unwrap();
                    near(b.coordinate(action),target);near(b.min[1-action.axis()],a.min[1-action.axis()]);near(b.max[1-action.axis()],a.max[1-action.axis()]);
                    assert_eq!(l.transform,before.transform);assert_eq!(l.size,before.size);assert_eq!(l.source,before.source);
                }
                assert_eq!(s.revision(),1);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);
            }
        }
    }
    #[test]
    fn rotated_parent_child_selected_together_no_double_translation(){
        let d=fixture();let mut d=parenting::assign(&d,"solid-red",Some("solid-blue"),t()).unwrap();
        // Change parent after bind so its correction has actual non-trivial
        // rotation/scale. Both descendants and ancestor need independent
        // final world deltas, not a duplicated inherited offset.
        let parent=d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-blue").unwrap();
        parent.transform.rotation+=36.;parent.transform.scale=[1.6,1.25];d.validate().unwrap();
        let child=layer(&d,"solid-red").unwrap();let parent_matrix=parenting::correction(&d,child,t()).unwrap();assert!(parent_matrix[1].abs()>0.2);
        let selected=ids(&["solid-blue","solid-red"]);
        let mut s=applied(&d,&selected,Reference::Composition,Action::Left);
        for id in &selected{
            let b=world_bounds(s.document(),layer(s.document(),id).unwrap(),t()).unwrap();
            let original=world_bounds(&d,layer(&d,id).unwrap(),t()).unwrap();
            near(b.min[0],0.);near(b.min[1],original.min[1]);near(b.max[1],original.max[1]);
        }
        assert_eq!(s.document().extensions[ parenting::EXT ],d.extensions[parenting::EXT]);s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);
        let s=applied(&d,&ids(&["solid-red"]),Reference::Composition,Action::Bottom);
        near(world_bounds(s.document(),layer(s.document(),"solid-red").unwrap(),t()).unwrap().max[1],d.composition().height as f64);
        assert_eq!(layer(s.document(),"solid-blue").unwrap(),layer(&d,"solid-blue").unwrap(),"unselected parent untouched");
    }
    #[test]
    fn keyed_and_separated_position_uses_native_playhead_semantics(){
        let mut d=editor::demo();let l=d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-red").unwrap();
        aetherflow_headless::channels::split(l,"position").unwrap();editor::feature(&mut d,"separate-dimensions.v1");editor::feature(&mut d,"transform-2d.v1");
        let before=layer(&d,"solid-red").unwrap().clone();
        let mut s=applied(&d,&ids(&["solid-red"]),Reference::Composition,Action::Left);
        let after=layer(s.document(),"solid-red").unwrap();
        let old_x=before.tracks.iter().find(|x|x.property=="positionX").unwrap();
        let new_x=after.tracks.iter().find(|x|x.property=="positionX").unwrap();
        assert_eq!(new_x.keys.len(),old_x.keys.len()+1);
        assert!(new_x.keys.iter().any(|k|k.time.compare(t()).is_eq()));
        for k in &old_x.keys{assert!(new_x.keys.contains(k));}
        assert_eq!(after.tracks.iter().find(|x|x.property=="positionY"),before.tracks.iter().find(|x|x.property=="positionY"),"orthogonal channel must not gain a key");
        assert!(after.tracks.iter().all(|x|x.property!="position"));
        s.undo(s.revision()).unwrap();assert_eq!(s.document(),&d);
        // Existing weighted combined handle at the playhead remains exactly
        // authored; only its Position value changes on the requested axis.
        let mut d=editor::demo();let l=d.composition_mut().layers.iter_mut().find(|l|l.id=="solid-red").unwrap();
        let pos=l.tracks.iter_mut().find(|x|x.property=="position").unwrap();pos.interpolation="weighted".into();
        pos.keys[0].tangents=Some(TemporalTangents{incoming:[0.2,0.1],outgoing:[0.4,0.2],outgoing_mode:Some(TemporalMode::Bezier),..Default::default()});
        editor::feature(&mut d,"eased-tracks.v1");editor::feature(&mut d,"weighted-tangents.v1");editor::feature(&mut d,"per-key-interpolation.v1");
        // Feature gate spelling follows the native validator; no synthetic
        // feature should be needed if per-side mode authoring is absent.
        d.validate().unwrap();
        let time=Time::new(0,1).unwrap();let before=layer(&d,"solid-red").unwrap().tracks.iter().find(|x|x.property=="position").unwrap().clone();
        let commands=plan(&d,&ids(&["solid-red"]),time,Reference::Composition,Action::Bottom).unwrap();let mut s=Session::new(d.clone()).unwrap();s.apply(s.revision(),&commands).unwrap();
        let after=layer(s.document(),"solid-red").unwrap().tracks.iter().find(|x|x.property=="position").unwrap();
        assert_eq!(after.keys.len(),before.keys.len());assert_eq!(after.keys[0].tangents,before.keys[0].tangents);assert_eq!(after.keys[0].time,before.keys[0].time);
        assert_eq!(after.keys[0].value[0],before.keys[0].value[0]);assert_ne!(after.keys[0].value[1],before.keys[0].value[1]);assert_eq!(after.keys[1],before.keys[1]);
    }
    #[test]
    fn editable_shape_geometry_bounds_not_raw_source_dimensions(){
        let (mut d,source,id)=shape_contents::create_item_layer_at(&fixture(),false,[120.,80.],[100.,70.]).unwrap();
        let a=d.assets.iter_mut().find(|a|a.id==source).unwrap();
        shape_contents::append_modifier(a.path_geometry.as_mut().unwrap(),shape_contents::Operator::Transform{
            anchor:[0.;2],offset:[45.,-20.],scale:[1.3,0.7],rotation:0.,
        });
        d.validate().unwrap();
        let l=layer(&d,&id).unwrap();let raw_bounds=l.size;
        let local=shape_contents::layer_bounds(&d,l,t()).unwrap().unwrap();
        assert!(local.0[0]>20.&&local.1[0]>raw_bounds[0]);
        let s=applied(&d,&ids(&[&id]),Reference::Composition,Action::Right);
        let b=world_bounds(s.document(),layer(s.document(),&id).unwrap(),t()).unwrap();
        near(b.max[0],d.composition().width as f64);
        assert_eq!(s.document().assets,d.assets,"native geometry recipe untouched");
        assert_eq!(layer(s.document(),&id).unwrap().path_style,layer(&d,&id).unwrap().path_style);
    }
    #[test]
    fn unsupported_mixed_selection_and_noop_refuse_without_changes(){
        let d=fixture();assert!(plan(&d,&BTreeSet::new(),t(),Reference::Composition,Action::Left).is_err());
        assert!(plan(&d,&ids(&["solid-red"]),t(),Reference::Selection,Action::Left).is_err());
        let (mixed,cube)=aetherflow_headless::primitives::add(&d,"cube").unwrap();
        assert!(plan(&mixed,&ids(&["solid-red",&cube]),t(),Reference::Composition,Action::Left).is_err());
        let mut driven=d.clone();let l=driven.composition_mut().layers.iter_mut().find(|l|l.id=="solid-red").unwrap();
        l.expressions.insert("positionX".into(),aetherflow_headless::expressions::Expression{version:1,enabled:true,source:"value+10".into()});
        assert!(plan(&driven,&ids(&["solid-red"]),t(),Reference::Composition,Action::Left).is_err());
        let s=applied(&d,&ids(&["solid-red"]),Reference::Composition,Action::Left);
        assert!(plan(s.document(),&ids(&["solid-red"]),t(),Reference::Composition,Action::Left).unwrap().is_empty());
    }
    fn studio()->Studio{
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.session=Session::new(fixture()).unwrap();
        s.selected="solid-red".into();s.ux.selected=ids(&["solid-blue","solid-red"]);s.sync_fields();s.frame=36;s
    }
    #[test]
    fn native_window_toggle_dock_and_actual_alignment_pointer_one_undo(){
        let mut s=studio();let ctx=egui::Context::default();
        assert!(!s.panel_visibility().iter().find(|(k,_,_)|k=="alignment").unwrap().2);
        s.dispatch("panel_alignment",&ctx);assert!(s.panel_visibility().iter().find(|(k,_,_)|k=="alignment").unwrap().2);
        s.dock_panel_edge("Alignment","right");assert!(serde_json::to_string(&s.ux.prefs.dock_tree).unwrap().contains("Alignment"));
        let p=serde_json::to_value(&s.ux.prefs).unwrap();assert_eq!(p["alignment"],true);
        s.dispatch("panel_alignment",&ctx);assert!(!s.panel_visibility().iter().find(|(k,_,_)|k=="alignment").unwrap().2);
        s.dispatch("panel_alignment",&ctx);assert!(s.panel_visibility().iter().find(|(k,_,_)|k=="alignment").unwrap().2);
        // Draw the real native docking route with every other panel hidden.
        // This exercises the registered panel without opening any viewport or GPU.
        for (_,name,_) in s.panel_visibility(){if name!="Alignment"{s.ux.prefs.hidden_panels.insert(name);}}
        let paint=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut out=ctx.run_ui(egui::RawInput{events,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(600.,320.))),..Default::default()},|ui|{
                let doc=s.session.snapshot().document;let frames=editor::timeline_frames(&doc).unwrap();
                s.docked_workspace(ui,&ctx,&doc,frames);
            });out.textures_delta.clear();
            assert!(s.ux.panel_regions.contains_key("Alignment"));
        };
        let click=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:egui::Modifiers::NONE};
        paint(&mut s,vec![]);paint(&mut s,vec![]);
        let (r,enabled):(Rect,bool)=ctx.data_mut(|d|d.get_temp(egui::Id::new(("alignment-button","H Center")))).unwrap();assert!(enabled);
        let before=s.session.snapshot().document;let rev=s.session.revision();let p=r.center();
        paint(&mut s,vec![egui::Event::PointerMoved(p),click(p,true)]);paint(&mut s,vec![click(p,false)]);
        assert_eq!(s.session.revision(),rev+1);
        for id in ["solid-blue","solid-red"]{near(world_bounds(s.session.document(),layer(s.session.document(),id).unwrap(),s.time()).unwrap().coordinate(Action::HorizontalCenter),s.session.document().composition().width as f64/2.);}
        s.history(false);assert_eq!(s.session.document(),&before);
        s.selected.clear();s.ux.selected.clear();s.fields_for=None;
        paint(&mut s,vec![]);
        let (r,enabled):(Rect,bool)=ctx.data_mut(|d|d.get_temp(egui::Id::new(("alignment-button","Left")))).unwrap();assert!(!enabled);
        let rev=s.session.revision();let p=r.center();paint(&mut s,vec![egui::Event::PointerMoved(p),click(p,true)]);paint(&mut s,vec![click(p,false)]);
        assert_eq!(s.session.revision(),rev);assert_eq!(s.session.document(),&before);
    }
}
