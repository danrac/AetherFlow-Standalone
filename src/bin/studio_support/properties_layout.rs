//! Properties-only layout. Ordinary layer cards remember their per-selection
//! expansion transiently. The composition Render Settings card uses explicit
//! UI preferences for its open state and selected tab, never project data.
use super::*;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(super) struct Scope {
    session: u64,
    document: String,
    composition: String,
    layer: String,
    project_item:bool,
}
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) enum Section {
    Geometry,
    Appearance,
    Transform,
    AssignedMaterial,
    Effects,
    Masks,
    Modifiers,
    Utilities,
    RenderSettings,
}
impl Section {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Geometry => "Geometry",
            Self::Appearance => "Appearance",
            Self::Transform => "Transform",
            Self::AssignedMaterial => "Assigned Material",
            Self::Effects => "Effects",
            Self::Masks => "Masks",
            Self::Modifiers => "Modifiers",
            Self::Utilities => "Utilities",
            Self::RenderSettings => "Render Settings",
        }
    }
    fn fill(self) -> Color32 {
        match self {
            Self::Geometry => Color32::from_rgb(30, 32, 37),
            Self::Appearance => Color32::from_rgb(34, 35, 40),
            Self::Transform => Color32::from_rgb(28, 30, 35),
            Self::AssignedMaterial => Color32::from_rgb(34, 35, 40),
            Self::Effects => Color32::from_rgb(33, 35, 41),
            Self::Masks => Color32::from_rgb(30, 33, 38),
            Self::Modifiers => Color32::from_rgb(35, 36, 42),
            Self::Utilities => Color32::from_rgb(27, 29, 34),
            Self::RenderSettings => Color32::from_rgb(32,34,40),
        }
    }
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase")]
pub enum RenderSettingsTab {
    #[default] Engine, MotionBlur, ColorManagement,
}
impl RenderSettingsTab{
    const ALL:[Self;3]=[Self::Engine,Self::MotionBlur,Self::ColorManagement];
    fn label(self)->&'static str{match self{Self::Engine=>"Engine / Render",Self::MotionBlur=>"Motion Blur",Self::ColorManagement=>"Color Management"}}
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
#[serde(default)]
pub struct RenderSettingsView {pub open:bool,pub tab:RenderSettingsTab}
pub(super) fn render_settings_tabs(ui:&mut egui::Ui,tab:&mut RenderSettingsTab){
    ui.horizontal_wrapped(|ui|{for v in RenderSettingsTab::ALL{ui.selectable_value(tab,v,v.label());}});
    ui.separator();
}
impl Studio {
    pub(super) fn properties_scope(&self) -> Scope {self.properties_layer_scope(&self.selected)}
    pub(super) fn properties_layer_scope(&self,id:&str)->Scope {
        let doc = self.session.document();
        Scope {
            session: self.session.session_id(),
            document: doc.document_id.clone(),
            composition: doc.composition().id.clone(),
            layer: id.to_owned(),
            project_item:false,
        }
    }
    pub(super) fn project_item_scope(&self,id:&str)->Scope{
        let doc=self.session.document();
        Scope{session:self.session.session_id(),document:doc.document_id.clone(),
            composition:String::new(),layer:id.to_owned(),project_item:true}
    }
}
pub(super) fn composition_scope(session:u64,doc:&Document,id:&str)->Scope{
    Scope{session,document:doc.document_id.clone(),composition:id.into(),layer:id.into(),project_item:true}
}
fn open_id(scope: &Scope, section: Section) -> egui::Id {
    egui::Id::new(("properties-panel-section-open-v2", scope, section))
}
/// Deliberately not persisted in egui's serialized memory. Re-selecting a
/// layer preserves intentional expansions in this session without sharing
/// them with other layers, sections, compositions or documents.
pub(super) fn section<R>(
    ui: &mut egui::Ui,
    scope: &Scope,
    kind: Section,
    title: &str,
    collapsible: bool,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let key=open_id(scope,kind);
    let mut open=!collapsible||ui.ctx().data(|data|data.get_temp::<bool>(key)).unwrap_or(false);
    let result=section_impl(ui,scope,kind,title,collapsible,&mut open,body);
    if collapsible{ui.ctx().data_mut(|d|d.insert_temp(key,open));}
    result
}
/// Composition card uses externally owned user preference state.
pub(super) fn controlled_section<R>(ui:&mut egui::Ui,scope:&Scope,kind:Section,title:&str,open:&mut bool,body:impl FnOnce(&mut egui::Ui)->R)->Option<R>{
    section_impl(ui,scope,kind,title,true,open,body)
}
fn section_impl<R>(ui:&mut egui::Ui,scope:&Scope,kind:Section,title:&str,collapsible:bool,open:&mut bool,body:impl FnOnce(&mut egui::Ui)->R)->Option<R>{
    let width=ui.available_width();
    let mut heading=Rect::NOTHING;
    let card = ui.push_id(("properties-card-v2", scope, kind), |ui| {
        egui::Frame::new()
            .fill(kind.fill())
            .stroke(egui::Stroke::new(1., Color32::from_rgb(63, 65, 73)))
            .corner_radius(4)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.set_width((width - 14.).max(0.));
                if collapsible {
                    let label = format!("{}  {title}", if *open { "▾" } else { "▸" });
                    let response = ui.add_sized(
                        [ui.available_width(), icons::PROPERTY_ROW_HEIGHT],
                        egui::Button::new("").left_text(label).truncate().frame(false),
                    );
                    heading = response.rect;
                    if response.clicked() {
                        *open=!*open;
                    }
                    response.widget_info(|| egui::WidgetInfo::selected(
                        egui::WidgetType::CollapsingHeader, true,*open,title,
                    ));
                    response.on_hover_text(format!("{} {title}", if *open { "Collapse" } else { "Expand" }));
                } else {
                    heading = ui.strong(title).rect;
                }
                if *open {
                    ui.add_space(2.);
                    Some(body(ui))
                } else { None }
            })
    }).inner;
    #[cfg(test)]
    ui.ctx().data_mut(|data| data.insert_temp(
        egui::Id::new(("properties-card-test", scope, kind)), (card.response.rect, heading,*open),
    ));
    ui.add_space(4.);
    card.inner
}
#[cfg(test)]
pub(super) fn section_geometry(ctx: &egui::Context, scope: &Scope, kind: Section) -> Option<(Rect,Rect,bool)> {
    ctx.data(|data| data.get_temp(egui::Id::new(("properties-card-test", scope, kind))))
}
#[cfg(test)]
pub(super) fn set_section_open_for_test(ctx: &egui::Context, scope: &Scope, kind: Section, open: bool) {
    ctx.data_mut(|data| data.insert_temp(open_id(scope,kind),open));
}

impl Studio {
    /// Only ordinary editable 2D shape/solid sources take the basic-first
    /// route. Text, footage, camera/light, 3D and other specialized controls
    /// retain their existing workflows.
    pub(super) fn has_basic_2d_shape_properties(&self) -> bool {
        let Some(layer) = self.layer() else { return false; };
        if layer.scene_3d || layer.extrusion.is_some() || layer.camera.is_some()
            || layer.light.is_some() || layer.kind != "solid" {
            return false;
        }
        layer.source.as_ref().is_none_or(|id| {
            self.session.document().assets.iter().any(|a| &a.id==id
                && matches!(a.kind.as_str(),"shape"|"solid") && a.primitive.is_none() && a.path.is_none())
        })
    }

    pub(super) fn basic_2d_shape_inspector(&mut self,ui:&mut egui::Ui) {
        let scope=self.properties_scope();
        if self.layer().is_none(){return;}
        ui.label("Name");
        let name=ui.text_edit_singleline(&mut self.name);
        let mut focused=name.has_focus();
        let mut dragging=false;
        let mut finished=name.lost_focus();
        if name.changed(){self.playing=false;self.inspector_field_dirty=true;}

        // One always-exposed Appearance card. Color first, then the real
        // shared/inline dimensions and remaining basic controls. Never
        // substitute instance Transform Scale for a source size edit.
        section(ui,&scope,Section::Appearance,"Appearance",false,|ui|{
            let Some(layer)=self.layer() else{return;};
            let instance_fill=layer.path_style.is_some()&&layer.source.as_ref().is_some_and(|id|{
                self.session.document().assets.iter().any(|a|&a.id==id&&a.kind=="shape"&&a.path_geometry.is_some())
            });
            if let Some(id)=layer.source.as_deref(){
                if instance_fill{self.shape_basic_fill_color(ui,&layer);}
                else{self.visual_item_fields(ui,id,false,true);}
            }else{
                icons::property_row(ui,"Color",|ui|{
                    let response=ui.color_edit_button_srgba_unmultiplied(&mut self.color);
                    if response.changed(){self.playing=false;self.inspector_field_dirty=true;}
                    focused|=response.has_focus();dragging|=response.dragged();finished|=response.lost_focus()||response.drag_stopped();
                });
            }
            // A fill edit may have made a new copy-on-write source. Resolve
            // this exact layer again before allowing shared geometry edits.
            let Some(current)=self.layer() else{return;};
            if let Some(id)=current.source.as_deref(){
                self.visual_item_fields(ui,id,true,false);
            }else{
                for (axis,label) in [(1,"Height"),(0,"Width")]{
                    icons::property_row(ui,label,|ui|{
                        let response=ui.add(icons::Number::new(&mut self.size[axis]).range(1.0..=10000.).suffix(" px"));
                        if response.changed(){self.playing=false;self.inspector_field_dirty=true;}
                        focused|=response.has_focus();dragging|=response.dragged();finished|=response.lost_focus()||response.drag_stopped();
                    });
                }
            }
            self.pen_geometry_properties(ui);
            if aetherflow_headless::document::can_feather_shape_edge(self.session.document(),&current){
                let mut amount=current.edge_feather;
                icons::property_row(ui,"Edge Feather",|ui|{
                    let edit=ui.add(egui::DragValue::new(&mut amount)
                        .range(0.0..=aetherflow_headless::document::SHAPE_EDGE_FEATHER_MAX)
                        .speed(0.5).suffix(" px"))
                        .on_hover_text("Soften the actual shape edge. Existing layer masks stay independent.");
                    if edit.changed()&&self.flush_fields(){
                        self.playing=false;
                        self.apply(vec![Command::Property{layer:current.id.clone(),property:"edgeFeather".into(),value:serde_json::json!(amount)}]);
                    }
                });
            }
            if let Some(current)=self.layer(){self.shape_basic_remaining_appearance(ui,&current);}
        });

        section(ui,&scope,Section::Transform,"Transform",true,|ui|{
            self.object_controls(ui);
            let (f,d,e)=self.transform_controls(ui);
            focused|=f;dragging|=d;finished|=e;
        });
        self.auto_commit_inspector_fields(focused,dragging,finished);
        self.properties_effects_card(ui,&scope);

        if self.layer().is_some_and(|l|!l.masks.is_empty()){
            section(ui,&scope,Section::Masks,"Masks",true,|ui|self.mask_controls_in_properties_card(ui));
        }
        // Geometry Contents (source and instance), Stroke Trim/Taper, and
        // generic per-layer modifiers remain distinct scopes at the bottom.
        self.properties_modifiers_card(ui,&scope,true);

    }

    pub(super) fn properties_effects_card(&mut self,ui:&mut egui::Ui,scope:&Scope){
        let count=self.layer().map_or(0,|l|l.effects.len());
        section(ui,scope,Section::Effects,&format!("Effects ({count})"),true,|ui|self.layer_effects_inspector_body(ui));
    }
    pub(super) fn properties_modifiers_card(&mut self,ui:&mut egui::Ui,scope:&Scope,shape_contents:bool){
        let count=self.layer().map_or(0,|l|l.modifiers.len());
        let title=if shape_contents{"Modifiers".to_owned()}else{format!("Modifiers ({count})")};
        section(ui,scope,Section::Modifiers,&title,true,|ui|{
            if shape_contents {
                if let Some(layer)=self.layer(){
                    let instance_fill=layer.path_style.is_some()&&layer.source.as_ref().is_some_and(|id|{
                        self.session.document().assets.iter().any(|a|&a.id==id&&a.kind=="shape"&&a.path_geometry.is_some())
                    });
                    if let Some(id)=layer.source.as_deref(){self.visual_item_advanced_controls(ui,id,instance_fill);}
                    if let Some(current)=self.layer(){self.shape_advanced_modifier_controls(ui,&current);}
                    ui.separator();
                    ui.strong(format!("Layer modifiers ({count})"));
                }
            }
            if let Some(layer)=self.layer(){self.modifier_controls_in_properties_card(ui,&layer);}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(dedicated:bool)->Studio{
        let (tx,_)=mpsc::sync_channel(1);let (_,rx)=mpsc::sync_channel(1);
        let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
        let mut doc=editor::blank();
        let selected=if dedicated{
            let (next,_,id)=aetherflow_headless::shape_contents::create_item_layer(&doc,false).unwrap();
            doc=next;id
        }else{
            let layer=&mut doc.composition_mut().layers[0];
            layer.size=[160.,90.];
            layer.shape=Some(aetherflow_headless::document::Shape{kind:"rectangle".into(),points:vec![[0.,0.],[160.,90.]]});
            let id=layer.id.clone();editor::feature(&mut doc,"shape-masks.v1");id
        };
        studio.session=Session::new(doc).unwrap();studio.select_layer(&selected);studio.sync_fields();studio
    }
    fn collect(shape:&egui::Shape,labels:&mut Vec<String>){
        match shape{
            egui::Shape::Text(t)=>labels.push(t.galley.text().to_owned()),
            egui::Shape::Vec(children)=>for child in children{collect(child,labels)},
            _=>{}
        }
    }
    fn frame(studio:&mut Studio,ctx:&egui::Context,width:f32,events:Vec<egui::Event>)->Vec<String>{
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,1400.))),events,..Default::default()},|root|{
            egui::CentralPanel::default().show(root,|ui|{egui::ScrollArea::vertical().show(ui,|ui|studio.inspector_ui(ui));});
        });
        let mut labels=Vec::new();for shape in &out.shapes{collect(&shape.shape,&mut labels);}
        out.textures_delta.clear();labels
    }
    #[test]
    fn shape_properties_basic_first_single_appearance_without_utilities(){
        for dedicated in [false,true]{
            for width in [300.,360.,440.]{
                let mut studio=fixture(dedicated);
                let before=studio.session.snapshot();let scope=studio.properties_scope();let ctx=egui::Context::default();
                let labels=frame(&mut studio,&ctx,width,vec![]);
                assert!(labels.iter().any(|x|x=="Width")&&labels.iter().any(|x|x=="Height"),"basic size visible: {labels:?}");
                assert!(labels.iter().any(|x|x=="Color"||x=="Fill Color"||x=="Color · linear RGB"),"basic color visible: {labels:?}");
                if dedicated{assert!(labels.iter().any(|x|x=="Stroke enabled"),"stroke visible: {labels:?}");}
                assert!(!labels.iter().any(|x|x.contains("Draw as new Shape Item")||x.contains("Draw legacy Trim Path")||x.contains("Apply positionX template")));
                let order=[Section::Appearance,Section::Transform,Section::Effects,Section::Modifiers];
                let mut previous=None;
                for kind in order{
                    let (rect,header,open)=section_geometry(&ctx,&scope,kind).expect("card drawn");
                    assert_eq!(open,kind==Section::Appearance,"{kind:?}");
                    assert!(rect.contains(header.center()));
                    if let Some(bottom)=previous{assert!(rect.top()>=bottom-0.5,"card order");}
                    previous=Some(rect.bottom());
                }
                assert!(section_geometry(&ctx,&scope,Section::Geometry).is_none());
                assert!(section_geometry(&ctx,&scope,Section::Utilities).is_none());
                let color=labels.iter().position(|x|x=="Color"||x=="Fill Color"||x=="Color · linear RGB").unwrap();
                let height=labels.iter().position(|x|x=="Height").unwrap();
                let width=labels.iter().position(|x|x=="Width").unwrap();
                assert!(color<height&&height<width,"color then Height then Width: {labels:?}");
                assert!(!labels.iter().any(|x|matches!(x.as_str(),"Utilities"|"Center"|"Center anchor"|"Center Anchor"|"Fill Canvas"|"Fill canvas")));
                assert_eq!(before.document,studio.session.snapshot().document);
                assert_eq!(before.revision,studio.session.revision());
            }
        }
    }

    #[test]
    fn project_item_uses_same_appearance_scope_and_edits_shared_source_not_timeline_instance(){
        let mut studio=fixture(true);let layer=studio.selected.clone();
        let source=studio.layer().unwrap().source.unwrap();
        let mut doc=studio.session.snapshot().document;
        let (other,Command::ReplaceDocument{document:next})=editor::instance(&doc,&source).unwrap()else{panic!("instance")};
        doc=next;
        studio.session=Session::new(doc).unwrap();studio.select_layer(&layer);studio.sync_fields();
        let before=studio.session.snapshot();let ctx=egui::Context::default();
        frame(&mut studio,&ctx,360.,vec![]);
        let layer_scope=studio.properties_scope();
        assert!(section_geometry(&ctx,&layer_scope,Section::Appearance).unwrap().2);
        studio.select_project_items(&source,egui::Modifiers::NONE);
        let labels=frame(&mut studio,&ctx,360.,vec![]);
        let asset_scope=studio.project_item_scope(&source);assert_ne!(asset_scope,layer_scope);
        assert!(section_geometry(&ctx,&asset_scope,Section::Appearance).unwrap().2);
        for unavailable in [Section::Geometry,Section::Transform,Section::Effects,Section::Masks,Section::Utilities]{
            assert!(section_geometry(&ctx,&asset_scope,unavailable).is_none(),"{unavailable:?} isn't a Project source property");
        }
        let c=labels.iter().position(|v|v=="Color · linear RGB").unwrap();
        let h=labels.iter().position(|v|v=="Height").unwrap();let w=labels.iter().position(|v|v=="Width").unwrap();
        assert!(c<h&&h<w);
        assert!(studio.ux.inspector_project);assert_eq!(studio.selected,layer);
        assert_eq!(before.revision,studio.session.revision());
        // The native Number widgets are emitted Height, Width, in that
        // order. Change Width through actual offscreen input.
        frame(&mut studio,&ctx,360.,vec![]);
        let key=ctx.viewport_id().0.with("number_field_order");
        let (_,ids)=ctx.data(|d|d.get_temp::<(u64,Vec<egui::Id>)>(key)).unwrap();
        let numbers=ids.into_iter().filter_map(|id|ctx.read_response(id)).collect::<Vec<_>>();
        assert_eq!(numbers.len(),2);
        let p=numbers[1].rect.center();
        for pressed in [true,false]{frame(&mut studio,&ctx,360.,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        frame(&mut studio,&ctx,360.,vec![]);
        frame(&mut studio,&ctx,360.,vec![egui::Event::Text("321".into())]);
        frame(&mut studio,&ctx,360.,vec![egui::Event::Key{key:egui::Key::Enter,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
        let after=studio.session.snapshot();
        let item=after.document.assets.iter().find(|a|a.id==source).unwrap();assert_eq!(item.size[0],321.);
        for id in [&layer,&other]{
            let a=before.document.composition().layers.iter().find(|l|&l.id==id).unwrap();
            let b=after.document.composition().layers.iter().find(|l|&l.id==id).unwrap();
            let mut expected=a.clone();expected.size=item.size;
            assert_eq!(&expected,b,"only shared source geometry dimensions change, not instance transforms/effects/source");
        }
        assert_eq!(after.revision,before.revision+1);
        studio.session.undo(studio.session.revision()).unwrap();assert_eq!(studio.session.snapshot().document,before.document);
        studio.session.redo(studio.session.revision()).unwrap();assert_eq!(studio.session.snapshot().document,after.document);
        frame(&mut studio,&ctx,360.,vec![]);
        let (_,header,_)=section_geometry(&ctx,&asset_scope,Section::Modifiers).unwrap();
        for pressed in [true,false]{frame(&mut studio,&ctx,360.,vec![egui::Event::PointerMoved(header.center()),egui::Event::PointerButton{pos:header.center(),button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);}
        let labels=frame(&mut studio,&ctx,360.,vec![]);
        assert!(labels.iter().any(|v|v=="Shape Contents"));
        assert!(labels.iter().any(|v|v=="Model profile"));
        assert!(!labels.iter().any(|v|v.contains("Layer modifiers")));
        studio.select_layer(&layer);studio.sync_fields();frame(&mut studio,&ctx,360.,vec![]);
        assert!(!section_geometry(&ctx,&layer_scope,Section::Modifiers).unwrap().2,"asset opening cannot leak to layer");
        studio.select_project_items(&source,egui::Modifiers::NONE);frame(&mut studio,&ctx,360.,vec![]);
        assert!(section_geometry(&ctx,&asset_scope,Section::Modifiers).unwrap().2);
    }
    #[test]
    fn project_unknown_or_unrelated_selection_does_not_fall_through_to_old_layer_properties(){
        let mut studio=fixture(true);let ctx=egui::Context::default();
        let mut doc=studio.session.snapshot().document;
        let mut item=doc.assets[0].clone();item.id="unrelated-imported".into();item.name="Independent imported item".into();
        item.kind="null".into();item.path=None;item.path_geometry=None;item.primitive=None;item.shape=None;
        item.size=[1.,1.];editor::feature(&mut doc,"null-items.v1");
        doc.assets.push(item);studio.session=Session::new(doc).unwrap();studio.sync_fields();
        studio.select_project_items("unrelated-imported",egui::Modifiers::NONE);
        let labels=frame(&mut studio,&ctx,360.,vec![]);
        assert!(labels.iter().any(|v|v=="Independent imported item"));
        assert!(!labels.iter().any(|v|v=="Fill Color"||v=="Transform"||v.contains("Effects (")));
        studio.select_project_items("missing-project-item",egui::Modifiers::NONE);
        let labels=frame(&mut studio,&ctx,360.,vec![]);
        assert!(labels.iter().any(|v|v=="Select a Project item to edit its source properties."));
        assert!(!labels.iter().any(|v|v=="Fill Color"||v=="Transform"||v.contains("Effects (")));
        assert!(studio.ux.inspector_project);
    }

    #[test]
    fn property_card_open_state_is_per_layer_and_section_without_document_edits(){
        let mut studio=fixture(true);let scope=studio.properties_scope();let ctx=egui::Context::default();
        let before=studio.session.snapshot();frame(&mut studio,&ctx,360.,vec![]);
        let (_,header,_)=section_geometry(&ctx,&scope,Section::Transform).unwrap();
        for pressed in [true,false]{
            frame(&mut studio,&ctx,360.,vec![egui::Event::PointerMoved(header.center()),egui::Event::PointerButton{pos:header.center(),button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);
        }
        let opened=frame(&mut studio,&ctx,360.,vec![]);
        assert!(section_geometry(&ctx,&scope,Section::Transform).unwrap().2);
        assert!(!section_geometry(&ctx,&scope,Section::Effects).unwrap().2);
        assert!(opened.iter().any(|s|s=="Position"));
        assert!(opened.iter().any(|s|s=="ƒx"),"prior compact FX controls retained");
        let prior=studio.selected.clone();
        let other=studio.session.document().composition().layers.iter().find(|l|l.id!=prior).unwrap().id.clone();
        studio.select_layer(&other);studio.sync_fields();
        let other_scope=studio.properties_scope();frame(&mut studio,&ctx,360.,vec![]);
        assert!(!section_geometry(&ctx,&other_scope,Section::Transform).unwrap().2);
        studio.select_layer(&prior);studio.sync_fields();frame(&mut studio,&ctx,360.,vec![]);
        assert!(section_geometry(&ctx,&scope,Section::Transform).unwrap().2,"reselect retains intentional layer expansion");
        assert_eq!(before.document,studio.session.snapshot().document);
        assert_eq!(before.revision,studio.session.revision());
    }
    #[test]
    fn relocated_pen_creation_modes_preserve_both_mode_flags_and_document(){
        let mut studio=fixture(true);
        studio.pen.new_shape=false;studio.pen.new_shape_dedicated=false;
        let ctx=egui::Context::default();let before=studio.session.snapshot();
        fn position(shape:&egui::Shape,label:&str)->Option<egui::Pos2>{
            match shape{
                egui::Shape::Text(t) if t.galley.text()==label=>Some(t.pos+t.galley.size()*0.5),
                egui::Shape::Vec(v)=>v.iter().find_map(|s|position(s,label)),
                _=>None
            }
        }
        let draw=|studio:&mut Studio,events:Vec<egui::Event>,label:&str|{
            let mut output=ctx.run_ui(egui::RawInput{events,..Default::default()},|ui|{studio.pen_creation_modes(ui);});
            let found=output.shapes.iter().find_map(|s|position(&s.shape,label));
            output.textures_delta.clear();found
        };
        for (label,dedicated) in [("Draw as new Shape Item",true),("Draw legacy Trim Path (3D plane)",false)]{
            let pos=draw(&mut studio,vec![],label).unwrap();
            for pressed in [true,false]{
                draw(&mut studio,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],label);
            }
            assert!(studio.pen.new_shape);
            assert_eq!(studio.pen.new_shape_dedicated,dedicated);
        }
        assert_eq!(before.document,studio.session.snapshot().document);
        assert_eq!(before.revision,studio.session.revision());
    }
    #[test]
    fn basic_inline_dimensions_resize_geometry_and_undo_as_one_transaction(){
        let mut studio=fixture(false);let before=studio.session.snapshot();
        studio.size=[240.,135.];studio.inspector_field_dirty=true;
        assert!(studio.flush_fields());
        let changed=studio.layer().unwrap();
        assert_eq!(changed.size,[240.,135.]);
        assert_eq!(changed.shape.unwrap().points,[[0.,0.],[240.,135.]]);
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document,before.document);
    }
}
