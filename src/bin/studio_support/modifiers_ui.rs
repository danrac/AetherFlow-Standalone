use super::*;
use aetherflow_headless::{
    document::{Key, Track},
    modifiers::{Modifier, PARAMETERS},
};
#[derive(Clone)]
struct ModifierDrag {
    layer: String,
    id: String,
}
fn modifier_card()->egui::Frame{
    egui::Frame::new().fill(Color32::from_rgb(25,29,37)).stroke(egui::Stroke::new(1.,Color32::from_rgb(65,70,83))).corner_radius(4).inner_margin(6)
}
fn modifier_header(ui:&mut egui::Ui,key:egui::Id,label:&str,enabled:&mut bool,required:bool,allow_drag:bool)->(bool,egui::Response,bool,bool){
    let mut open=ui.ctx().data(|data|data.get_temp::<bool>(key).unwrap_or(true));
    let mut changed=false;
    let mut remove=false;
    let mut handle=None;
    ui.horizontal(|ui|{
        if required{ui.add_enabled(false,egui::Checkbox::without_text(enabled)).on_hover_text("Input must remain enabled");}
        else{changed|=ui.checkbox(enabled,"").on_hover_text("Enable modifier").changed();}
        let (rect,response)=ui.allocate_exact_size(egui::vec2((ui.available_width()-if allow_drag{26.}else{0.}).max(40.),24.),egui::Sense::click_and_drag());
        if response.clicked(){open=!open;ui.ctx().data_mut(|data|data.insert_temp(key,open));}
        ui.painter().rect_filled(rect,3.,if response.hovered()||response.dragged(){Color32::from_rgb(55,63,72)}else{Color32::from_rgb(36,40,49)});
        ui.painter().text(rect.left_center()+egui::vec2(6.,0.),egui::Align2::LEFT_CENTER,if open{"▾"}else{"▸"},egui::FontId::proportional(12.),Color32::from_gray(210));
        ui.painter().text(rect.left_center()+egui::vec2(22.,0.),egui::Align2::LEFT_CENTER,label,egui::FontId::proportional(12.),Color32::from_rgb(220,218,232));
        let response=if allow_drag{response.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Click to expand/collapse; drag to reorder")}else{response.on_hover_text("Click to expand/collapse")};
        if allow_drag&&response.dragged(){ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);}
        handle=Some(response);
        if allow_drag&&ui.small_button("×").on_hover_text("Remove modifier").clicked(){remove=true;}
    });
    (open,handle.unwrap(),changed,remove)
}
/// Keep a drag's tentative percentage local to the actual Inspector widget.
/// One complete pointer gesture commits one native document/Undo step; a lost
/// focus, Escape or intervening revision cannot publish a stale draft.
fn field_weight_slider(ui:&mut egui::Ui,id:egui::Id,context:(u64,u64),authored:f64)->Option<f64>{
    #[derive(Clone,Copy)]
    struct Draft{context:(u64,u64),percent:Option<f64>}
    let old=ui.ctx().data(|d|d.get_temp::<Draft>(id));
    let stale=old.is_some_and(|d|d.context!=context);
    let current=old.filter(|d|d.context==context);
    let cancelled=ui.input(|i|!i.focused||i.key_pressed(egui::Key::Escape));
    let blocked=cancelled||stale||current.is_some_and(|d|d.percent.is_none());
    let mut percent=if blocked{authored*100.}else{current.and_then(|d|d.percent).unwrap_or(authored*100.)};
    let mut response=None;
    ui.horizontal(|ui|{
        let r=ui.add(egui::Slider::new(&mut percent,0.0..=100.0).step_by(0.1).show_value(false))
            .on_hover_text("Layer influence: 0% bypasses this field; 100% applies its full blend. Drag and release to apply.");
        ui.label(format!("{:.1}%",percent));
        response=Some(r);
    });
    let r=response.unwrap();
    #[cfg(test)]
    ui.ctx().data_mut(|d|d.insert_temp(id.with("slider-test"),r.rect));
    let down=ui.input(|i|i.pointer.primary_down());
    let completed=r.drag_stopped()||r.clicked();
    if blocked{
        ui.ctx().data_mut(|d|if down{d.insert_temp(id,Draft{context,percent:None});}else{d.remove::<Draft>(id);});
        return None;
    }
    if down&&(r.is_pointer_button_down_on()||r.dragged())&&(r.changed()||current.is_some()){
        ui.ctx().data_mut(|d|d.insert_temp(id,Draft{context,percent:Some(percent)}));
        return None;
    }
    if completed||(r.changed()&&!down){
        ui.ctx().data_mut(|d|d.remove::<Draft>(id));
        let weight=(percent/100.).clamp(0.,1.);
        return (weight!=authored).then_some(weight);
    }
    if !down{ui.ctx().data_mut(|d|d.remove::<Draft>(id));}
    None
}
impl Studio {
    /// The explicit placement action authors the controller and its normal
    /// typed workflow in one edit. Navigation resolves the actual controller,
    /// never a copied mesh or a second graph for an existing controller.
    fn create_and_open_3d_mograph_placements(&mut self,source:&str){
        use aetherflow_headless::{mograph,mograph_workflow,workflows as wf};
        if !self.flush_fields(){return}
        let snap=self.session.snapshot();
        // This "+" action is only offered for an eligible rigid mesh source.
        if aetherflow_headless::mograph3d::mesh(&snap.document,snap.document.composition(),source).is_none(){
            self.status="Select an eligible native 3D mesh source for placements".into();return;
        }
        let (next,id)=match mograph_workflow::attach_template(&snap.document,source){
            Ok(v)=>v,Err(e)=>{self.status=e;return;}
        };
        let comp=next.composition();
        let binding=wf::read(&next).ok().and_then(|book|book.workflows.into_iter().find(|w|w.id==id))
            .and_then(|w|w.nodes.into_iter().find(|n|n.object_mesh_instances&&n.item.as_deref()==Some(comp.id.as_str())))
            .and_then(|n|n.object_layer.map(|owner|(owner,n.id)));
        let Some((owner,node))=binding.filter(|(owner,_)|comp.layers.iter().find(|l|&l.id==owner)
            .is_some_and(|l|matches!(mograph::source(l),Some(mograph::Source::Mesh(id)) if id==source)))else{
            self.status="Native placement workflow did not identify its real mesh controller".into();return;
        };
        self.apply(vec![Command::ReplaceDocument{document:next}]);
        // A refused edit must never navigate or select a stale provisional owner.
        if self.session.revision()==snap.revision{return;}
        let current=self.session.shared_document();
        if !current.composition().layers.iter().any(|l|l.id==owner)
            || !wf::read(&current).is_ok_and(|b|b.workflows.iter().any(|w|w.id==id&&w.nodes.iter().any(|n|n.id==node&&n.object_layer.as_deref()==Some(owner.as_str())))){return;}
        self.select_layer(&owner);
        self.status=self.open_linked_workflow(&id,Some(&node)).map_or_else(|e|e,|_|"Opened native MoGraph placement workflow".into());
    }
    pub(super) fn mograph_controls(&mut self,ui:&mut egui::Ui,doc:&aetherflow_headless::document::Document,layer:&Layer) {
        use aetherflow_headless::mograph::{self,Source};
        if let Some(curve)=aetherflow_headless::curve3d::get(doc,layer){
            self.curve_editor(ui,layer,curve);return;
        }
        if aetherflow_headless::mograph3d::mesh(doc,doc.composition(),&layer.id).is_some(){
            let button=ui.button("+ 3D MoGraph placements").on_hover_text("Share this mesh and its material. Open its native placement workflow. Hide the original to see just the generated instances.");
            #[cfg(test)]
            ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("create-3d-mograph-placements-test"),button.rect));
            if button.clicked(){
                self.create_and_open_3d_mograph_placements(&layer.id);
            }
            return;
        }
        if mograph::source(layer).is_none() {
            let input=Source::Layer(layer.id.clone());
            if mograph::content(doc,doc.composition(),&input).is_ok(){
                if ui.button("+ MoGraph from layer").on_hover_text("Link live source content, animation, and alpha. The original remains independently visible and editable.").clicked(){
                    let mut next=doc.clone();
                    match mograph::create(&mut next,input){
                        Ok(id)=>{
                            self.apply(vec![Command::ReplaceDocument{document:next}]);
                            if self.session.shared_document().composition().layers.iter().any(|l|l.id==id){ self.select_layer(&id); }
                        },
                        Err(e)=>self.status=e.to_string(),
                    }
                }
            }else{ui.weak("Select a supported 2D source or a rigid mesh without effects or masks.");}
            return;
        }
        // Existing native controllers expose their binding in the actual Input
        // node/card. No duplicate hierarchy or source-animation checkbox here.

    }

    pub(super) fn modifier_controls(&mut self, ui: &mut egui::Ui, layer: &Layer) {
        self.modifier_controls_scoped(ui,layer,true,None);
    }
    pub(super) fn modifier_controls_in_properties_card(&mut self,ui:&mut egui::Ui,layer:&Layer){
        self.modifier_controls_scoped(ui,layer,false,None);
    }
    pub(super) fn modifier_node_inspector(&mut self,ui:&mut egui::Ui,layer:&Layer,id:&str){
        self.modifier_controls_scoped(ui,layer,false,Some(id));
    }
    fn distribution_integer_value(&mut self,ui:&mut egui::Ui,layer:&Layer,modifier:&str,property:&str,label:&str,mut value:u32,range:std::ops::RangeInclusive<u32>,draft:bool)->Option<u32>{
        if draft{if let Some(v)=self.instance_array_draft_value(&layer.id,modifier,property){value=v as u32;}}
        let response=icons::property_row(ui,label,|ui|ui.add(icons::Number::new(&mut value).range(range)));
        #[cfg(test)] ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("instance-numeric-draft-test",modifier,property)),response.rect));
        if draft{
            let existing=self.instance_array_draft_value(&layer.id,modifier,property).is_some();
            if existing||response.changed()&&(response.dragged()||response.drag_started()){
                let staged=if response.changed(){self.stage_instance_array_drag(response.id,&layer.id,modifier,property,value as f64)}else{existing};
                if staged&&response.drag_stopped(){self.finish_instance_array_drag(Some(response.id));}
                // A stale or conflicting gesture must not fall back to a per-event document commit.
                ui.ctx().request_repaint();return None;
            }
        }
        response.changed().then_some(value)
    }
    fn modifier_controls_scoped(&mut self,ui:&mut egui::Ui,layer:&Layer,wrap:bool,only:Option<&str>){
        use aetherflow_headless::mograph::{self,Node,Field,FieldBlend,Source,SurfaceMode};
        let generator=mograph::source(layer).is_some();
        let explicit_instances=mograph::explicit_chain(layer).is_some();
        let doc=self.session.shared_document();
        if only.is_none(){
        if let Some(curve)=aetherflow_headless::curve3d::get(&doc,layer){self.curve_editor(ui,layer,curve);return;}
        if aetherflow_headless::mograph3d::mesh(&doc,doc.composition(),&layer.id).is_some(){
            self.mograph_controls(ui,&doc,layer);
        }
        if generator&&layer.scene_3d{
            match aetherflow_headless::mograph3d::plan(&doc,&layer.id,self.time(),aetherflow_headless::parenting3d::IDENTITY){
                Ok(b)=>{ui.weak(format!("{} visible of {} shared mesh candidates",b.placements.iter().filter(|p|p.opacity>0.).count(),b.placements.len()));}
                Err(e)=>{ui.colored_label(Color32::LIGHT_RED,e.to_string());}
            }
        }
        if !generator&&mograph::content(&doc,doc.composition(),&Source::Layer(layer.id.clone())).is_ok(){
            self.mograph_controls(ui,&doc,layer);
        }
        }
        let curves=if generator {doc.composition().layers.iter().filter(|l|if layer.scene_3d{aetherflow_headless::mograph3d::guide(&doc,doc.composition(),&l.id).is_some()}else{mograph::path_source(&doc,doc.composition(),&l.id).is_some()}).map(|l|(l.id.clone(),l.name.clone())).collect::<Vec<_>>()}else{vec![]};
        let fields=layer.modifiers.iter().filter_map(|m|match m.node{Some(Node::Field(f))=>Some((m.id.clone(),format!("{f:?} Field"))),Some(Node::FieldStack{..})=>Some((m.id.clone(),"Field Stack".into())),_=>None}).collect::<Vec<_>>();
        let leaves=layer.modifiers.iter().filter(|m|matches!(m.node,Some(Node::Field(_)))).map(|m|m.id.clone()).collect::<Vec<_>>();
        let surfaces=if generator&&layer.scene_3d{doc.composition().layers.iter().filter(|l|aetherflow_headless::mograph3d::surface_target(&doc,doc.composition(),&l.id).is_some()&&!matches!(mograph::source(layer),Some(Source::Mesh(id))if id==&l.id)).map(|l|(l.id.clone(),l.name.clone())).collect::<Vec<_>>()}else{vec![]};
        let mut body=|ui:&mut egui::Ui| {
            if layer.camera.is_some() || layer.light.is_some() || layer.matte.is_some() || layer.effects.iter().any(|e|e.kind=="roto_brush") {
                ui.weak("Visual 2D/3D layers supported; cameras, lights, track mattes and Roto cannot use modifiers.");return;
            }
            let mut stack=layer.modifiers.clone();
            let mut changed=false;let mut remove=None;let mut reorder=None;
            if only.is_none(){ui.menu_button("+ Modifier",|ui| {
                for (kind,label) in [("array",if generator{"Instance"}else{"Array / Repeater"}),("transform","Transform"),("drift","Drift"),("wiggle","Wiggle")] {
                    if ui.button(label).clicked() {
                        let mut n=1;while stack.iter().any(|m|m.id==format!("modifier-{n}")) {n+=1;}
                        stack.push(Modifier::new(kind,format!("modifier-{n}")));changed=true;ui.close();
                    }
                }
                if generator{
                    let mut add=|ui:&mut egui::Ui,label:&str,kind:&str,node:Node|{
                        if ui.button(label).clicked(){
                            let mut n=1;
                            while stack.iter().any(|m|m.id==format!("{kind}-{n}")) {n+=1}
                            let mut op=Modifier::new(kind,format!("{kind}-{n}"));
                            if kind=="grid"||kind=="randomize"{
                                let d=if kind=="grid"{100.}else{20.};
                                op.values.insert("x".into(),d);
                                op.values.insert("y".into(),d);
                            }
                            op.node=Some(node);
                            stack.push(op);
                            changed=true;
                            ui.close();
                        }
                    };
                    add(ui,"Randomize","randomize",Node::Randomize);
                    add(ui,"Field Stack","field-stack",Node::FieldStack{sources:vec![],blend:FieldBlend::Multiply});
                    for (id,name) in &curves{
                        add(ui,&format!("Path Distribution · {name}"),"path",Node::Path{layer:id.clone(),orient:true,wrap:false});
                    }
                    if curves.is_empty(){ui.weak(if layer.scene_3d{"Add a 3D Curve for Path Distribution."}else{"Add a 2D Shape for Path Distribution."});}
                    for kind in [Field::Spherical,Field::Linear,Field::Noise]{
                        add(ui,&format!("{kind:?} Field"),"field",Node::Field(kind));
                    }
                }
            });}
            let time=self.time();
            for (i,m) in stack.iter_mut().enumerate() {
                if only.is_some_and(|id|id!=m.id){continue;} 
                let open_id=egui::Id::new(("modifier-card",self.session.session_id(),doc.composition().id.clone(),layer.id.clone(),m.id.clone()));
                if let Some(Node::Input(s))=&mut m.node{
                    modifier_card().show(ui,|ui|{
                    let (open,_,_,_)=modifier_header(ui,open_id,"Input",&mut m.enabled,true,false);
                    if !open{return;}
                    let previous=s.clone();
                    ui.menu_button(format!("Content ← {s:?}"),|ui|{
                        for l in &doc.composition().layers{
                            if layer.scene_3d{
                                if aetherflow_headless::mograph3d::mesh(&doc,doc.composition(),&l.id).is_some(){
                                    changed|=ui.selectable_value(s,Source::Mesh(l.id.clone()),format!("Mesh · {}",l.name)).changed();
                                }
                                continue;
                            }
                            let input=Source::Layer(l.id.clone());
                            if mograph::content(&doc,doc.composition(),&input).is_ok(){
                                changed|=ui.selectable_value(s,input,format!("Layer · {}",l.name)).changed();
                            }
                        }
                        if layer.scene_3d{return;}
                        for a in &doc.assets{
                            let input=Source::Item(a.id.clone());
                            if mograph::content(&doc,doc.composition(),&input).is_ok(){
                                changed|=ui.selectable_value(s,input,format!("Item · {}",a.name)).changed();
                            }
                        }
                    });
                    if *s!=previous && m.source_animation_origin.is_some(){
                        match mograph::source_animation_origin(&doc,s){
                            Ok(origin)=>m.source_animation_origin=origin,
                            Err(e)=>{self.status=e.to_string();*s=previous;}
                        }
                    }
                    if matches!(s,Source::Layer(_)){
                        egui::CollapsingHeader::new("Advanced source options").default_open(false).show(ui,|ui|{
                            let mut inherit=m.source_animation_origin.is_some();
                            if ui.checkbox(&mut inherit,"Inherit source animation").on_hover_text("Read source-local animated transforms live without duplicating its keys. Existing disabled bindings are preserved.").changed(){
                                if !inherit{m.source_animation_origin=None;changed=true;}
                                else{match mograph::source_animation_origin(&doc,s){Ok(origin)=>{m.source_animation_origin=origin;changed=true;},Err(e)=>self.status=e.to_string()}}
                            }
                        });
                    }
                    });ui.add_space(4.);
                    continue;
                }
                let card=modifier_card().show(ui,|ui| {
                ui.push_id((&layer.id,m.id.clone()),|ui| {
                    let label=if explicit_instances{m.kind.clone()}else{format!("⠿ {}",m.kind)};
                    let (open,handle,enabled_changed,remove_clicked)=modifier_header(ui,open_id,&label,&mut m.enabled,false,true);
                    changed|=enabled_changed;
                    if !explicit_instances{handle.dnd_set_drag_payload(ModifierDrag{layer:layer.id.clone(),id:m.id.clone()});}
                    // Preserve remove operation as a compact card action; the
                    // actual header itself owns expansion and reorder.
                    if remove_clicked{remove=Some(i);}
                    if open {
                        let target_wire=generator&&layer.scene_3d&&matches!(m.kind.as_str(),"array"|"grid"|"surface"|"path"|"radial")&&aetherflow_headless::mograph_instance_source::target_wired(&doc,&doc.composition().id,&layer.id,&m.id);
                        if generator&&matches!(m.kind.as_str(),"array"|"grid"|"surface"|"path"|"radial"){
                            let mut mode=m.kind.clone();
                            icons::property_row(ui,"Placement",|ui|{
                                let combo=ui.add_enabled_ui(!target_wire,|ui|egui::ComboBox::from_id_salt("instance-placement").selected_text(match mode.as_str(){"grid"=>"Matrix / Grid","surface"=>"Surface","path"=>"Path","radial"=>"Radial",_=>"Array"}).show_ui(ui,|ui|{
                                    ui.selectable_value(&mut mode,"array".into(),"Array");
                                    let grid=ui.selectable_value(&mut mode,"grid".into(),"Matrix / Grid");
                                    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("instance-mode-grid-test"),grid.rect));
                                    #[cfg(not(test))]let _=grid;
                                    let radial=ui.selectable_value(&mut mode,"radial".into(),"Radial");
                                    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("instance-mode-radial-test"),radial.rect));
                                    let _=radial;
                                    if layer.scene_3d {
                                        let surface=ui.add(egui::Button::selectable(mode=="surface",if surfaces.is_empty(){"Surface · connect target"}else{"Surface"}))
                                            .on_hover_text("Connect independent native Geometry to Target Geometry. The instance source cannot target itself.");
                                        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("instance-mode-surface-test"),(surface.rect,surface.enabled())));
                                        if surface.clicked(){if surfaces.is_empty(){self.status="Surface placement is waiting for independent Target Geometry. Connect a native target in this workflow; current placement is retained until that connection succeeds.".into();}else{mode="surface".into();}ui.close();}
                                    }
                                    let path=ui.add_enabled(!curves.is_empty(),egui::Button::selectable(mode=="path","Path"))
                                        .on_disabled_hover_text(if layer.scene_3d{"Add a native 3D Curve as the path guide."}else{"Add a 2D Shape as the path guide."});
                                    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("instance-mode-path-test"),(path.rect,path.enabled())));
                                    if path.clicked(){mode="path".into();ui.close();}
                                })).inner;
                                #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("instance-mode-combo-test"),combo.response.rect));
                                #[cfg(not(test))]let _=combo;
                            });
                            if target_wire{ui.weak("Placement and surface target follow the connected Target Geometry wire. Disconnect it to change them here.");}
                            else if layer.scene_3d&&surfaces.is_empty(){ui.weak("Surface is available via the Target Geometry wire; connect an independent native surface. Current placement stays live until a valid target is connected.");}
                            if mode!=m.kind{
                                let mut candidate=m.clone();
                                candidate.kind=mode.clone();
                                if mode!="grid"{candidate.grid_depth_layers=None;}
                                if mode!="surface"&&candidate.surface_density_workflow.is_some(){self.status="Disconnect the live Density graph wire before changing placement.".into();}
                                if mode!="surface"{candidate.surface_placement=None;candidate.surface_density_map=None;}
                                candidate.node=match mode.as_str(){"radial"=>Some(Node::Radial{axis:mograph::RadialAxis::Z,orient:false}),"grid"=>Some(Node::Grid{rows:2}),"surface"=>surfaces.first().map(|(id,_)|Node::Surface{layer:id.clone()}),"path"=>curves.first().map(|(id,_)|Node::Path{layer:id.clone(),orient:true,wrap:false}),_=>None};
                                if mode!="surface"&&candidate.surface_density_workflow.is_some(){}
                                else if candidate.tracks.iter().any(|t|!mograph::parameter(&candidate,&t.property)){self.status="Remove incompatible animated placement parameters before switching modes; existing keys are preserved.".into();}
                                else if mode=="grid"&&candidate.copies>32{self.status="Matrix columns × rows × depth layers must be at most 64; reduce copies first.".into();}
                                else{if mode!="radial"{candidate.values.retain(|key,_|!mograph::radial_parameter(key));}*m=candidate;changed=true;}
                            }
                        }
                        if let Some(Node::Radial{axis,orient})=&mut m.node{
                            if layer.scene_3d{icons::property_row(ui,"Axis",|ui|{
                                egui::ComboBox::from_id_salt("radial-axis").selected_text(format!("{axis:?}")).show_ui(ui,|ui|{
                                    for value in [mograph::RadialAxis::X,mograph::RadialAxis::Y,mograph::RadialAxis::Z]{changed|=ui.selectable_value(axis,value,format!("{value:?}")).changed();}
                                });
                            });}
                            changed|=ui.checkbox(orient,"Follow angle").on_hover_text("Rotate the source with each radial angle; unset retains the source orientation.").changed();
                        }
                        if let Some(Node::Surface{layer:target})=&mut m.node{
                            let mut options=m.surface_placement.clone().unwrap_or_default();
                            let old=options.clone();
                            ui.add_enabled_ui(!target_wire,|ui|{ui.menu_button(format!("Surface ← {}",surfaces.iter().find(|(id,_)|id==target).map_or(target.as_str(),|(_,name)|name.as_str())),|ui|{
                                for(id,name)in &surfaces{
                                    let supported=options.mode==SurfaceMode::Area||aetherflow_headless::mograph3d::cube_surface_target(&doc,doc.composition(),id).is_some();
                                    if ui.add_enabled(supported,egui::Button::selectable(target==id,name)).on_disabled_hover_text("Vertices and Face Centers require a raw native Cube. Select Area before changing target.").clicked(){*target=id.clone();changed=true;ui.close();}
                                }
                            });});
                            let cube=aetherflow_headless::mograph3d::cube_surface_target(&doc,doc.composition(),target).is_some();
                            icons::property_row(ui,"Distribution",|ui|{
                                let combo=egui::ComboBox::from_id_salt("surface-distribution").selected_text(match options.mode{SurfaceMode::Area=>"Area-weighted",SurfaceMode::Vertices=>"Vertices",SurfaceMode::FaceCenters=>"Face Centers"}).show_ui(ui,|ui|{
                                    ui.selectable_value(&mut options.mode,SurfaceMode::Area,"Area-weighted");
                                    for(mode,label)in[(SurfaceMode::Vertices,"Vertices"),(SurfaceMode::FaceCenters,"Face Centers")]{
                                        let choice=ui.add_enabled(cube&&(mode!=SurfaceMode::Vertices||(m.surface_density_map.is_none()&&m.surface_density_workflow.is_none())),egui::Button::selectable(options.mode==mode,label)).on_disabled_hover_text("Requires a raw Cube; unlink Density map before selecting Vertices (UV seams are ambiguous).");
                                        #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("surface-distribution-choice-test",label)),choice.rect));
                                        if choice.clicked(){options.mode=mode;ui.close();}
                                    }
                                });
                                #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("surface-distribution-combo-test"),combo.response.rect));
                                #[cfg(not(test))]let _=combo;
                            });
                            if options.mode!=SurfaceMode::FaceCenters{options.faces=None;}
                            let align=ui.checkbox(&mut options.align_normal,"Align +Z to surface normal").on_hover_text("Native target-local tangent defines roll; source local rotation remains an editable offset.");
                            #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("surface-normal-align-test"),align.rect));
                            #[cfg(not(test))]let _=align;
                            if options.mode==SurfaceMode::FaceCenters{
                                let mut selected=options.faces.clone().unwrap_or_else(||(0..6).collect());
                                ui.horizontal(|ui|{
                                    if ui.small_button("All faces").clicked(){selected=(0..6).collect();}
                                    if ui.small_button("None").clicked(){selected.clear();}
                                });
                                for(i,face)in aetherflow_headless::quad_model::FACES.into_iter().enumerate(){
                                    let i=i as u8;let mut on=selected.contains(&i);
                                    let response=ui.checkbox(&mut on,format!("{face:?}"));
                                    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("surface-face-selection-test",i)),response.rect));
                                    if response.changed(){
                                        if on{selected.push(i);selected.sort_unstable();}else{selected.retain(|&v|v!=i);}
                                    }
                                }
                                options.faces=(selected.len()!=6).then_some(selected);
                                ui.weak("Six authored Cube faces, not render triangles. Excluded faces retain stable instance IDs.");
                            }else if options.mode==SurfaceMode::Vertices{ui.weak("Eight certified Cube corners, no UV duplicates.");}
                            else{ui.weak("Samples evaluated native mesh area; no height displacement.");}
                            let density_assets=doc.assets.iter().filter(|a|aetherflow_headless::mograph_density::is_image(a)).collect::<Vec<_>>();
                            ui.add_enabled_ui(options.mode!=SurfaceMode::Vertices&&m.surface_density_workflow.is_none(),|ui|{icons::property_row(ui,"Density map",|ui|{
                                let combo=egui::ComboBox::from_id_salt("surface-density-map").selected_text(m.surface_density_map.as_ref().and_then(|id|density_assets.iter().find(|a|a.id==*id)).map_or("None",|a|a.name.as_str())).show_ui(ui,|ui|{
                                    changed|=ui.selectable_value(&mut m.surface_density_map,None,"None (all candidates)").changed();
                                    for a in density_assets{let item=ui.selectable_value(&mut m.surface_density_map,Some(a.id.clone()),&a.name);changed|=item.changed();
                                        #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new(("surface-density-map-item-test",&a.id)),item.rect));
                                    }
                                });
                                #[cfg(test)] ui.data_mut(|d|d.insert_temp(egui::Id::new("surface-density-map-combo-test"),combo.response.rect));
                                #[cfg(not(test))] let _=combo;
                            });});
                            if m.surface_density_workflow.is_some(){ui.weak("Live Workflow Density · edit or disconnect its Image wire in Node Editor.");}
                            ui.weak("PNG numeric red (alpha ignored) · black excludes, white retains. Uses native UVs; no display-color conversion.");


                            if options!=old{
                                m.surface_placement=(options!=Default::default()).then_some(options);
                                changed=true;
                            }
                        }
                        if let Some(Node::FieldStack{sources,blend})=&mut m.node{
                            icons::property_row(ui,"Blend",|ui|{
                                egui::ComboBox::from_id_salt("field-stack-blend").selected_text(format!("{blend:?}")).show_ui(ui,|ui|{
                                    for value in [FieldBlend::Add,FieldBlend::Multiply,FieldBlend::Min,FieldBlend::Max,FieldBlend::Subtract]{changed|=ui.selectable_value(blend,value,format!("{value:?}")).changed();}
                                });
                            });
                            let mut remove_source=None;let mut move_source=None;
                            let revision=(self.session.session_id(),self.session.revision());
                            for i in 0..sources.len(){
                            let leaf=sources[i].clone();
                            let mut settings=m.field_layers.get(&leaf).copied().unwrap_or_default();
                            let original=settings;
                            let weight_id=egui::Id::new(("field-layer-weight",&layer.id,&m.id,&leaf));
                            ui.push_id(&leaf,|ui|{
                            ui.horizontal(|ui|{
                                ui.label(format!("{} · {}",i+1,sources[i]));
                                let up=ui.add_enabled(i>0,egui::Button::new("↑"));if up.clicked(){move_source=Some(i);}
                                let remove=ui.small_button("×");if remove.clicked(){remove_source=Some(i);}
                                #[cfg(test)]
                                ui.ctx().data_mut(|d|{d.insert_temp(weight_id.with("up-test"),up.rect);d.insert_temp(weight_id.with("remove-test"),remove.rect);});
                            });
                            icons::property_row(ui,"Weight",|ui|{if let Some(weight)=field_weight_slider(ui,weight_id,revision,settings.weight){settings.weight=weight;}});
                            let invert=ui.checkbox(&mut settings.inverted,"Invert").on_hover_text("Invert this leaf's sampled falloff before blending; its native spatial Field stays unchanged.");
                            #[cfg(test)]
                            ui.ctx().data_mut(|d|d.insert_temp(weight_id.with("invert-test"),invert.rect));
                            });
                            if settings!=original{
                                if settings==mograph::FieldLayerSettings::default(){m.field_layers.remove(&leaf);}
                                else{m.field_layers.insert(leaf,settings);}
                                changed=true;
                            }
                            }
                            if let Some(i)=remove_source{let leaf=sources.remove(i);m.field_layers.remove(&leaf);changed=true;}
                            if let Some(i)=move_source{if i>0&&i<sources.len(){sources.swap(i,i-1);changed=true;}}
                            if sources.len()<8{ui.menu_button("+ Field",|ui|{for id in &leaves{if !sources.contains(id)&&ui.button(id).clicked(){sources.push(id.clone());changed=true;ui.close();}}});}
                            ui.weak("Ordered influence blend; disabled or 0% fields bypass. First contributing field fades from the blend's neutral (Multiply/Min: full, others: zero). Empty/fully bypassed stack = full weight.");
                        }
                        if let Some(Node::Grid{rows})=m.node{
                            let depth=mograph::grid_depth(m);
                            if let Some(value)=self.distribution_integer_value(ui,layer,&m.id,"$rows","Rows",rows,1..=(64/m.copies.saturating_mul(depth)).max(1),generator&&layer.scene_3d){
                                m.node=Some(Node::Grid{rows:value});changed=true;
                            }
                            if generator&&layer.scene_3d{
                                let rows=match m.node{Some(Node::Grid{rows})=>rows,_=>unreachable!()};
                                if let Some(value)=self.distribution_integer_value(ui,layer,&m.id,"$depth","Depth Layers",depth,1..=(64/m.copies.saturating_mul(rows)).max(1),true){
                                    if mograph::set_grid_depth(m,value){changed=true;}
                                }
                            }
                        }
                        if let Some(Node::Path{layer:curve,orient,wrap})=&mut m.node{
                            ui.menu_button(format!("Curve · {curve}"),|ui|{
                                for (id,name) in &curves{changed|=ui.selectable_value(curve,id.clone(),name.as_str()).changed();}
                            });
                            changed|=ui.checkbox(orient,"Align to tangent").changed();
                            changed|=ui.checkbox(wrap,"Wrap open path").changed();
                        }
                        if generator&&(matches!(m.kind.as_str(),"transform"|"randomize")||mograph::is_distribution(m)){
                            ui.menu_button(format!("Weight ← {}",m.field_id.as_deref().unwrap_or("Full")),|ui|{
                                changed|=ui.selectable_value(&mut m.field_id,None,"Full · disconnect").changed();
                                for (id,kind) in &fields{
                                    changed|=ui.selectable_value(&mut m.field_id,Some(id.clone()),format!("{kind} · {id}")).changed();
                                }
                            });
                        }
                        if !mograph::is_field(m)&&!matches!(m.node,Some(Node::Path{..})){ui.horizontal(|ui| {
                            changed |= ui.selectable_value(&mut m.per_instance,true,"Per Instance").changed();
                            changed |= ui.selectable_value(&mut m.per_instance,false,"Whole Group").changed();
                        });}
                        let instance_offsets=generator&&matches!(m.kind.as_str(),"transform"|"randomize");
                        if instance_offsets&&m.per_instance{
                            use aetherflow_headless::modifiers::InstanceTransformSpace;
                            ui.horizontal(|ui|{
                                ui.label("Offset axes");
                                let world=ui.selectable_value(&mut m.instance_transform_space,None,"World");changed|=world.changed();
                                let local=ui.selectable_value(&mut m.instance_transform_space,Some(InstanceTransformSpace::Local),"Local").on_hover_text("Use each instance's current axes; on an aligned surface Z is the normal");changed|=local.changed();
                                #[cfg(test)]{ui.ctx().data_mut(|d|{d.insert_temp(egui::Id::new(("instance-offset-world-test",&m.id)),world.rect);d.insert_temp(egui::Id::new(("instance-offset-local-test",&m.id)),local.rect);});}
                            });
                            ui.weak("XYZ scale follows instance axes; Local translation uses unscaled axes.");
                        }else if instance_offsets&&aetherflow_headless::modifiers::uses_instance_transform(m){
                            ui.weak("Whole Group uses existing world transform; per-instance offset settings are retained.");
                        }
                        if mograph::is_distribution(m) {
                            if m.kind=="surface"&&m.surface_placement.as_ref().is_some_and(|p|p.mode!=SurfaceMode::Area){ui.weak(format!("{} topology candidates",mograph::copies(m)));}
                            else{let label=if m.kind=="grid"{"Columns"}else if m.kind=="surface"{"Samples"}else if m.kind=="radial"{"Count"}else{"Copies (including original)"};let max=match m.node{Some(Node::Grid{rows})=>(64/rows.saturating_mul(mograph::grid_depth(m))).max(1),_=>64};if let Some(value)=self.distribution_integer_value(ui,layer,&m.id,"$copies",label,m.copies,1..=max,generator&&layer.scene_3d){m.copies=value;changed=true;}}
                        }
                        if (m.node.is_none()&&(m.kind=="wiggle"||m.per_instance)) || matches!(m.node,Some(Node::Randomize|Node::Field(Field::Noise)|Node::Surface{..}|Node::Radial{..})) {
                            if let Some(value)=self.distribution_integer_value(ui,layer,&m.id,"$seed","Seed",m.seed,0..=u32::MAX,generator&&layer.scene_3d&&mograph::is_distribution(m)){m.seed=value;changed=true;}
                            if m.per_instance && !matches!(m.node,Some(Node::Field(_))) {changed |=ui.checkbox(&mut m.shuffle,"Shuffle delay order").changed();}
                        }
                        for (name,label,_,min,max) in PARAMETERS {
                            if !mograph::parameter(m,name){continue;}
                            if aetherflow_headless::modifiers::instance_axis_parameter(name)&&!(instance_offsets&&m.per_instance){continue;}
                            if aetherflow_headless::modifiers::spatial_parameter(name) && !layer.scene_3d {continue;}
                            if (*name=="frequency" && m.kind!="wiggle") || (*name=="scale" && ["wiggle","drift"].contains(&m.kind.as_str())) || (*name=="delay" && !m.per_instance) {continue;}
                            let label=if m.kind=="grid"&&matches!(*name,"x"|"y"|"z"){format!("{} Spacing · px",name.to_uppercase())}else if m.kind=="drift" && ["x","y","z","rotation","rotationX","rotationY"].contains(name) {format!("{label}/s")} else if layer.scene_3d && *name=="rotation" {"Rotation Z · °".into()} else {label.to_string()};
                            let placement_draft=generator&&layer.scene_3d&&mograph::is_distribution(m)&&!m.tracks.iter().any(|t|t.property==*name);
                            let mut value=if placement_draft{self.instance_array_draft_value(&layer.id,&m.id,name).unwrap_or_else(||m.value(name,time).unwrap_or(0.))}else{m.value(name,time).unwrap_or(0.)};
                            let key=m.tracks.iter().find(|t|t.property==*name).and_then(|t|t.keys.iter().position(|k|k.time==time));
                            let toggle=std::cell::Cell::new(false);
                            let array_response=std::cell::Cell::new(None::<(egui::Id,bool,bool)>);
                            let edit=icons::property_columns(
                                ui,
                                icons::PROPERTY_ANIMATION_GUTTER,
                                |ui| toggle.set(icons::animation_key(ui, icons::keyframe_icon(key.is_some()), "Add/remove key at playhead; edited animated values are keyed").clicked()),
                                |ui,width| {ui.add_sized([width,icons::PROPERTY_ROW_HEIGHT],egui::Label::new(&label).truncate()).on_hover_text(&label);},
                                |ui| {let response=ui.add(icons::Number::new(&mut value).speed(0.1).range(*min..=*max));
                                    if placement_draft{array_response.set(Some((response.id,response.dragged()||response.drag_started(),response.drag_stopped())));
                                        #[cfg(test)]ui.data_mut(|d|{ d.insert_temp(egui::Id::new(("instance-numeric-draft-test",&m.id,*name)),response.rect); if *name=="x"{d.insert_temp(egui::Id::new(("instance-array-x-draft-test",&m.id)),response.rect);} });}
                                    #[cfg(test)]if aetherflow_headless::modifiers::instance_axis_parameter(name){ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("instance-offset-scale-test",&m.id,*name)),response.rect));}
                                    response.changed()},
                            );
                            let toggle=toggle.get();
                            if let Some((field,dragged,stopped))=array_response.get(){
                                let existing=self.instance_array_draft_value(&layer.id,&m.id,name).is_some();
                                if !toggle&&(existing||edit&&dragged){
                                    let staged=if edit{self.stage_instance_array_drag(field,&layer.id,&m.id,name,value)}else{existing};
                                    if staged&&stopped{self.finish_instance_array_drag(Some(field));}
                                    ui.ctx().request_repaint();continue;
                                }
                            }
                                if edit || toggle {
                                    changed=true;
                                    if let Some(key_index) = key.filter(|_|toggle) {
                                        let track=m.tracks.iter_mut().find(|t|t.property==*name).unwrap();track.keys.remove(key_index);
                                        m.tracks.retain(|t|!t.keys.is_empty());
                                        m.values.insert(name.to_string(),value);
                                    } else if toggle || m.tracks.iter().any(|t|t.property==*name) {
                                        if !m.tracks.iter().any(|t|t.property==*name){m.tracks.push(Track{property:name.to_string(),interpolation:"linear".into(),keys:vec![]});}
                                        let track=m.tracks.iter_mut().find(|t|t.property==*name).unwrap();
                                        track.keys.retain(|k|k.time!=time);track.keys.push(Key{time,value:serde_json::json!(value),tangents:None});track.keys.sort_by(|a,b|a.time.compare(b.time));
                                    } else {m.values.insert(name.to_string(),value);}
                                }
                        }
                    }
                });
                });
                let area=card.response.rect.intersect(ui.clip_rect());
                ui.add_space(4.);
                if let Some(payload)=egui::DragAndDrop::payload::<ModifierDrag>(ui.ctx()).filter(|p|!explicit_instances&&p.layer==layer.id && p.id!=m.id) {
                    if ui.input(|i|i.pointer.interact_pos()).is_some_and(|p|area.contains(p)) {
                        let after=layer.modifiers.iter().position(|m|m.id==payload.id).is_some_and(|from|from<i);
                        ui.painter().hline(area.x_range(),if after {area.bottom()} else {area.top()},egui::Stroke::new(2.,Color32::from_rgb(112,140,160)));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        if ui.input(|i|i.pointer.any_released()) {egui::DragAndDrop::take_payload::<ModifierDrag>(ui.ctx());reorder=Some((payload.id.clone(),i));}
                    }
                }
            }
            if let Some(i)=remove {let removed=stack.remove(i);for op in &mut stack{if op.field_id.as_ref()==Some(&removed.id){op.field_id=None;}if let Some(Node::FieldStack{sources,..})=&mut op.node{sources.retain(|id|id!=&removed.id);op.field_layers.remove(&removed.id);}}changed=true;}
            if let Some((id,b))=reorder {if let Some(a)=stack.iter().position(|m|m.id==id) {let item=stack.remove(a);stack.insert(b,item);changed=true;}}
            if changed {
                if let Err(e)=mograph::reconcile_instance_stack(&layer.modifiers,&mut stack){self.status=e.to_string();return;}
                let mut doc=self.session.snapshot().document;
                if let Some(l)=doc.composition_mut().layers.iter_mut().find(|l|l.id==layer.id){l.modifiers=stack;}
                if !doc.required_features.iter().any(|f|f=="layer-modifiers.v1"){doc.required_features.push("layer-modifiers.v1".into());}
                if doc.composition().layers.iter().find(|l|l.id==layer.id).is_some_and(mograph::inherits_source_animation){editor::feature(&mut doc,mograph::SOURCE_ANIMATION_FEATURE);}
                if layer.scene_3d {editor::feature(&mut doc,"layer-modifiers-3d.v1");if layer.modifiers.is_empty() && !doc.composition().layers.iter().find(|l|l.id==layer.id).unwrap().modifiers.is_empty(){doc.composition_mut().scene_samples=4;editor::feature(&mut doc,"scene-antialias.v1");}}
                if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(mograph::uses_radial){editor::feature(&mut doc,mograph::RADIAL_INSTANCE_FEATURE);}
                if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(mograph::uses_matrix3d){editor::feature(&mut doc,mograph::MATRIX_3D_FEATURE);}
                if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(mograph::uses_unified){editor::feature(&mut doc,mograph::UNIFIED_INSTANCE_FEATURE);}
                if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(|m|m.surface_placement.is_some()){editor::feature(&mut doc,mograph::SURFACE_PLACEMENT_FEATURE);}
                if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(|m|m.surface_density_map.is_some()){editor::feature(&mut doc,aetherflow_headless::mograph_density::FEATURE);}
                if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(|m|!m.field_layers.is_empty()){editor::feature(&mut doc,mograph::FIELD_LAYER_FEATURE);}
                if doc.composition().layers.iter().flat_map(|l|&l.modifiers).any(aetherflow_headless::modifiers::uses_instance_transform){editor::feature(&mut doc,aetherflow_headless::modifiers::INSTANCE_TRANSFORM_FEATURE);}
                self.apply(vec![Command::ReplaceDocument{document:doc}]);
            }
        };
        if wrap {
            egui::CollapsingHeader::new(format!("Modifiers ({})",layer.modifiers.len())).id_salt((&layer.id,"modifiers")).default_open(generator).show(ui,body);
        } else {
            body(ui);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn instance_offsets_actual_inspector_pointer_local_axis_scale_undo_reopen(){
        use aetherflow_headless::{mograph::{self,Node,SurfaceMode,SurfacePlacement},mograph3d,primitives,modifiers::{self,InstanceTransformSpace},parenting3d as mat};
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let(d,src)=primitives::add(&editor::blank(),"cube").unwrap();let(d,target)=primitives::add(&d,"cube").unwrap();
        let(mut d,owner)=mograph3d::create(&d,&src).unwrap();editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);editor::feature(&mut d,mograph::SURFACE_PLACEMENT_FEATURE);
        d.composition_mut().layers.iter_mut().find(|l|l.id==target).unwrap().object_transform.as_mut().unwrap().rotation=[26.,31.,7.];
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(Node::Surface{layer:target});
        l.modifiers[1].surface_placement=Some(SurfacePlacement{mode:SurfaceMode::FaceCenters,align_normal:true,faces:None});
        l.modifiers.push(modifiers::Modifier::new("transform","offset".into()));
        let mut random=modifiers::Modifier::new("randomize","random-offset".into());random.node=Some(Node::Randomize);l.modifiers.push(random);
        d.validate().unwrap();s.apply(vec![Command::ReplaceDocument{document:d}]);s.select_layer(&owner);
        let before=s.session.snapshot();let ctx=egui::Context::default();
        for theme in [egui::Theme::Dark,egui::Theme::Light]{ctx.style_mut_of(theme,|style|style.animation_time=0.);}
        let selected=std::cell::Cell::new("offset");
        let render=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1500.))),events,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,selected.get());});
        let button=|p,pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        let center=|id:egui::Id|ctx.data(|d|d.get_temp::<Rect>(id)).unwrap().center();
        render(&mut s,vec![]);
        let p=center(egui::Id::new(("instance-offset-local-test","offset")));
        render(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);render(&mut s,vec![button(p,false)]);render(&mut s,vec![]);
        let local=s.session.snapshot();assert_eq!(local.revision,before.revision+1);
        assert_eq!(s.layer().unwrap().modifiers[2].instance_transform_space,Some(InstanceTransformSpace::Local));
        assert!(local.document.required_features.iter().any(|f|f==modifiers::INSTANCE_TRANSFORM_FEATURE));
        let original=mograph3d::plan(&local.document,&owner,s.time(),mat::IDENTITY).unwrap().placements;
        let p=center(egui::Id::new(("instance-offset-scale-test","offset","scaleX")));let q=p+egui::vec2(20.,0.);
        render(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);render(&mut s,vec![egui::Event::PointerMoved(q)]);render(&mut s,vec![button(q,false)]);render(&mut s,vec![]);
        let edited=s.session.snapshot();assert!(s.layer().unwrap().modifiers[2].value("scaleX",s.time()).unwrap()>1.);
        let changed=mograph3d::plan(&edited.document,&owner,s.time(),mat::IDENTITY).unwrap().placements;
        assert_eq!(changed.iter().map(|p|&p.identity).collect::<Vec<_>>(),original.iter().map(|p|&p.identity).collect::<Vec<_>>());
        assert_ne!(changed[0].world,original[0].world);
        assert_eq!(aetherflow_headless::document::Document::parse(&edited.document.serialize().unwrap()).unwrap(),edited.document);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,local.document);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
        s.session.redo(s.session.revision()).unwrap();s.session.redo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,edited.document);
        selected.set("random-offset");render(&mut s,vec![]);
        let p=center(egui::Id::new(("instance-offset-local-test","random-offset")));
        render(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);render(&mut s,vec![button(p,false)]);render(&mut s,vec![]);
        assert_eq!(s.layer().unwrap().modifiers[3].instance_transform_space,Some(InstanceTransformSpace::Local));
        let random_local=s.session.snapshot();
        let p=center(egui::Id::new(("instance-offset-scale-test","random-offset","randomScaleZ")));let q=p+egui::vec2(8.,0.);
        render(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);render(&mut s,vec![egui::Event::PointerMoved(q)]);render(&mut s,vec![button(q,false)]);render(&mut s,vec![]);
        assert!(s.layer().unwrap().modifiers[3].value("randomScaleZ",s.time()).unwrap()>0.);
        let settled=s.session.snapshot();assert_eq!(aetherflow_headless::document::Document::parse(&settled.document.serialize().unwrap()).unwrap(),settled.document);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,random_local.document);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,edited.document);
    }
    #[test]
    fn surface_topology_actual_inspector_pointer_modes_mask_alignment_undo(){
        use aetherflow_headless::{mograph::{self,Node,SurfaceMode},mograph3d,primitives,parenting3d as mat};
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let(d,src)=primitives::add(&editor::blank(),"cube").unwrap();let(d,target)=primitives::add(&d,"cube").unwrap();
        let(mut d,owner)=mograph3d::create(&d,&src).unwrap();editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
        let l=d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
        l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(Node::Surface{layer:target.clone()});l.modifiers[1].copies=24;
        d.validate().unwrap();
        s.apply(vec![Command::ReplaceDocument{document:d}]);s.select_layer(&owner);
        let before=s.session.snapshot();let ctx=egui::Context::default();
        for theme in [egui::Theme::Dark,egui::Theme::Light]{ctx.style_mut_of(theme,|style|style.animation_time=0.);}
        let render=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1500.))),events,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"array-1");});
        let click=|s:&mut Studio,p:egui::Pos2|{let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};render(s,vec![egui::Event::PointerMoved(p),event(true)]);render(s,vec![event(false)]);};
        let center=|id:egui::Id|ctx.data(|d|d.get_temp::<Rect>(id)).unwrap().center();
        let choose=|s:&mut Studio,label:&str|{
            render(s,vec![]);click(s,center(egui::Id::new("surface-distribution-combo-test")));render(s,vec![]);
            click(s,center(egui::Id::new(("surface-distribution-choice-test",label))));render(s,vec![]);
        };
        choose(&mut s,"Vertices");
        assert_eq!(s.session.revision(),before.revision+1);
        let l=s.layer().unwrap();assert_eq!(l.modifiers[1].id,"array-1");assert_eq!(l.modifiers[1].surface_placement.as_ref().unwrap().mode,SurfaceMode::Vertices);
        assert_eq!(mograph3d::plan(s.session.document(),&owner,s.time(),mat::IDENTITY).unwrap().placements.len(),8);
        choose(&mut s,"Face Centers");assert_eq!(s.session.revision(),before.revision+2);
        let l=s.layer().unwrap();assert_eq!(l.modifiers[1].surface_placement.as_ref().unwrap().mode,SurfaceMode::FaceCenters);
        let full=mograph3d::plan(s.session.document(),&owner,s.time(),mat::IDENTITY).unwrap().placements.iter().map(|p|p.identity.clone()).collect::<Vec<_>>();
        assert_eq!(full.len(),6);
        click(&mut s,center(egui::Id::new("surface-normal-align-test")));render(&mut s,vec![]);
        assert!(s.layer().unwrap().modifiers[1].surface_placement.as_ref().unwrap().align_normal);
        click(&mut s,center(egui::Id::new(("surface-face-selection-test",1u8))));render(&mut s,vec![]);
        let l=s.layer().unwrap();assert_eq!(l.modifiers[1].surface_placement.as_ref().unwrap().faces.as_deref(),Some(&[0,2,3,4,5][..]));
        let masked=mograph3d::plan(s.session.document(),&owner,s.time(),mat::IDENTITY).unwrap();
        assert_eq!(masked.placements.iter().map(|p|p.identity.clone()).collect::<Vec<_>>(),full);assert_eq!(masked.placements[1].opacity,0.);
        assert_eq!(mograph::source(&l),Some(&mograph::Source::Mesh(src)));
        let after=s.session.snapshot();assert_eq!(after.revision,before.revision+4);
        assert_eq!(aetherflow_headless::document::Document::parse(&after.document.serialize().unwrap()).unwrap(),after.document);
        s.session.undo(s.session.revision()).unwrap();assert!(s.layer().unwrap().modifiers[1].surface_placement.as_ref().unwrap().faces.is_none());
        s.session.redo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,after.document);
        for _ in 0..4{s.session.undo(s.session.revision()).unwrap();}
        assert_eq!(s.session.snapshot().document,before.document);
    }
    #[test]
    fn surface_density_actual_inspector_pointer_one_undo(){
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let(doc,source)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
        let(doc,target)=aetherflow_headless::primitives::add(&doc,"cube").unwrap();
        let(mut doc,owner)=aetherflow_headless::mograph3d::create(&doc,&source).unwrap();
        editor::feature(&mut doc,aetherflow_headless::mograph::UNIFIED_INSTANCE_FEATURE);
        let path=std::env::temp_dir().join("surface-density-inspector.png");
        image::GrayImage::from_pixel(8,8,image::Luma([255])).save(&path).unwrap();
        let item=aetherflow_headless::media::import(&path,&std::env::temp_dir(),"density-test".into()).unwrap();
        doc.assets.push(item);editor::feature(&mut doc,"project-items.v1");editor::feature(&mut doc,"media-sources.v1");
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
        l.modifiers[1].kind="surface".into();l.modifiers[1].node=Some(aetherflow_headless::mograph::Node::Surface{layer:target});
        doc.validate().unwrap();s.apply(vec![Command::ReplaceDocument{document:doc}]);s.select_layer(&owner);
        let before=s.session.snapshot();let ctx=egui::Context::default();
        for theme in [egui::Theme::Dark,egui::Theme::Light]{ctx.style_mut_of(theme,|style|style.animation_time=0.);}
        let render=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1400.))),events,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"array-1");});
        let click=|s:&mut Studio,p:egui::Pos2|{let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};render(s,vec![egui::Event::PointerMoved(p),event(true)]);render(s,vec![event(false)]);};
        render(&mut s,vec![]);
        let combo=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("surface-density-map-combo-test"))).unwrap().center();
        click(&mut s,combo);render(&mut s,vec![]);
        let option=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("surface-density-map-item-test","density-test")))).unwrap().center();
        click(&mut s,option);
        assert_eq!(s.layer().unwrap().modifiers[1].surface_density_map.as_deref(),Some("density-test"),"{}",s.status);
        assert_eq!(s.session.revision(),before.revision+1);
        render(&mut s,vec![]);
        let modes=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("surface-distribution-combo-test"))).unwrap().center();
        click(&mut s,modes);render(&mut s,vec![]);
        let vertices=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("surface-distribution-choice-test","Vertices")))).unwrap().center();
        click(&mut s,vertices);
        assert_eq!(s.session.revision(),before.revision+1);
        assert_eq!(s.layer().unwrap().modifiers[1].surface_density_map.as_deref(),Some("density-test"));
        let after=s.session.snapshot().document;assert_eq!(aetherflow_headless::document::Document::parse(&after.serialize().unwrap()).unwrap(),after);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
    }
    #[test]
    fn actual_field_layer_inspector_weight_drag_invert_reorder_remove_and_history(){
        use aetherflow_headless::mograph::{self,Field,FieldBlend,Node,Source};
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let mut doc=editor::blank();
        let owner=mograph::create(&mut doc,Source::Layer("solid-blue".into())).unwrap();
        editor::feature(&mut doc,mograph::UNIFIED_INSTANCE_FEATURE);
        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap();
        l.modifiers[1].field_id=Some("combined".into());
        let mut first=Modifier::new("field","first".into());first.node=Some(Node::Field(Field::Spherical));
        let mut second=Modifier::new("field","second".into());second.node=Some(Node::Field(Field::Linear));
        let mut stack=Modifier::new("field-stack","combined".into());stack.node=Some(Node::FieldStack{sources:vec!["first".into(),"second".into()],blend:FieldBlend::Multiply});
        l.modifiers.extend([first.clone(),second.clone(),stack]);doc.validate().unwrap();
        s.apply(vec![Command::ReplaceDocument{document:doc}]);s.select_layer(&owner);
        let before=s.session.snapshot();let ctx=egui::Context::default();
        let render=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1000.))),events,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"combined");});
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        let click=|s:&mut Studio,pos|{render(s,vec![egui::Event::PointerMoved(pos),button(pos,true)]);render(s,vec![button(pos,false)]);};
        let key=|leaf:&str,part:&str|egui::Id::new(("field-layer-weight",&owner,"combined",leaf)).with(part);
        let rect=|leaf,part|ctx.data(|d|d.get_temp::<Rect>(key(leaf,part))).unwrap();
        render(&mut s,vec![]);render(&mut s,vec![]);
        let slider=rect("first","slider-test");
        let p=egui::pos2(slider.left()+slider.width()*0.75,slider.center().y);
        let q=egui::pos2(slider.left()+slider.width()*0.32,slider.center().y);
        render(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);
        render(&mut s,vec![egui::Event::PointerMoved(q)]);
        assert_eq!(s.session.revision(),before.revision,"drag not committed until release");
        render(&mut s,vec![button(q,false)]);
        assert_eq!(s.session.revision(),before.revision+1,"one weight gesture one Undo");
        let get=|s:&Studio|s.layer().unwrap().modifiers.last().unwrap().clone();
        let weighted=get(&s);let value=weighted.field_layers["first"].weight;assert!((0.15..0.5).contains(&value));assert!(!weighted.field_layers["first"].inverted);
        assert!(s.session.document().required_features.contains(&mograph::FIELD_LAYER_FEATURE.into()));
        click(&mut s,rect("first","invert-test").center());
        assert_eq!(s.session.revision(),before.revision+2);let inverted=get(&s);assert_eq!(inverted.field_layers["first"].weight,value);assert!(inverted.field_layers["first"].inverted);
        // Leaf IDs, source fields/gizmo parameters and consumer binding unchanged.
        let l=s.layer().unwrap();assert_eq!(l.modifiers[2],first);assert_eq!(l.modifiers[3],second);assert_eq!(l.modifiers[1].field_id.as_deref(),Some("combined"));
        click(&mut s,rect("second","up-test").center());
        let reordered=get(&s);assert!(matches!(&reordered.node,Some(Node::FieldStack{sources,..})if sources==&["second".to_string(),"first".to_string()]));assert_eq!(reordered.field_layers,inverted.field_layers);
        render(&mut s,vec![]);
        click(&mut s,rect("first","remove-test").center());
        let removed=get(&s);assert!(removed.field_layers.is_empty());assert!(matches!(&removed.node,Some(Node::FieldStack{sources,..})if sources==&["second".to_string()]));
        assert!(s.layer().unwrap().modifiers.iter().any(|m|m.id=="first"),"disconnect leaves source Field");
        assert_eq!(s.session.revision(),before.revision+4);
        let after=s.session.snapshot().document;
        assert_eq!(aetherflow_headless::document::Document::parse(&after.serialize().unwrap()).unwrap(),after);
        for _ in 0..4{s.session.undo(s.session.revision()).unwrap();}assert_eq!(s.session.snapshot().document,before.document);
        for _ in 0..4{s.session.redo(s.session.revision()).unwrap();}assert_eq!(s.session.snapshot().document,after);
    }

    #[test]
    fn radial_instance_actual_inspector_mode_pointer_one_undo(){
        use aetherflow_headless::{mograph::{self,Node},mograph3d};
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let(d,source)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();let(doc,owner)=mograph3d::create(&d,&source).unwrap();
        s.apply(vec![Command::ReplaceDocument{document:doc}]);s.select_layer(&owner);
        let before=s.session.snapshot();let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let render=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1400.))),events,focused:true,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"array-1");});
        let click=|s:&mut Studio,p:egui::Pos2|{let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};render(s,vec![egui::Event::PointerMoved(p),event(true)]);render(s,vec![event(false)]);};
        render(&mut s,vec![]);let combo=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("instance-mode-combo-test"))).unwrap().center();click(&mut s,combo);render(&mut s,vec![]);
        let option=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("instance-mode-radial-test"))).unwrap().center();click(&mut s,option);
        let l=s.layer().unwrap();assert_eq!(l.modifiers[1].id,"array-1");assert!(matches!(l.modifiers[1].node,Some(Node::Radial{axis:mograph::RadialAxis::Z,orient:false})));
        assert_eq!(s.session.revision(),before.revision+1);let after=s.session.snapshot();assert!(after.document.required_features.contains(&mograph::RADIAL_INSTANCE_FEATURE.into()));
        assert_eq!(aetherflow_headless::document::Document::parse(&after.document.serialize().unwrap()).unwrap(),after.document);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
    }

    #[test]
    fn radial_2d_instance_actual_inspector_mode_pointer_one_undo(){
        use aetherflow_headless::mograph::{self,Node,Source};
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let mut doc=editor::blank();let owner=mograph::create(&mut doc,Source::Layer("solid-blue".into())).unwrap();
        s.apply(vec![Command::ReplaceDocument{document:doc}]);s.select_layer(&owner);
        let before=s.session.snapshot();let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let render=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1400.))),events,focused:true,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"array-1");});
        let click=|s:&mut Studio,p:egui::Pos2|{let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};render(s,vec![egui::Event::PointerMoved(p),event(true)]);render(s,vec![event(false)]);};
        render(&mut s,vec![]);let combo=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("instance-mode-combo-test"))).unwrap().center();click(&mut s,combo);render(&mut s,vec![]);
        let option=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("instance-mode-radial-test"))).unwrap().center();click(&mut s,option);
        let l=s.layer().unwrap();assert_eq!(l.modifiers[1].id,"array-1");assert!(matches!(l.modifiers[1].node,Some(Node::Radial{axis:mograph::RadialAxis::Z,orient:false})));
        assert_eq!(s.session.revision(),before.revision+1);let after=s.session.snapshot();assert!(after.document.required_features.contains(&mograph::RADIAL_INSTANCE_FEATURE.into()));
        assert_eq!(aetherflow_headless::document::Document::parse(&after.document.serialize().unwrap()).unwrap(),after.document);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
    }

    #[test]
    fn unified_instance_actual_inspector_mode_pointer_one_undo(){
        use aetherflow_headless::mograph::{self,Source,Node};
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let mut doc=editor::blank();
        let owner=mograph::create(&mut doc,Source::Layer("solid-blue".into())).unwrap();
        s.apply(vec![Command::ReplaceDocument{document:doc}]);s.select_layer(&owner);
        let before=s.session.snapshot();let ctx=egui::Context::default();
        for theme in [egui::Theme::Dark,egui::Theme::Light]{ctx.style_mut_of(theme,|style|style.animation_time=0.);}
        let render=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1400.))),events,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"array-1");});
        let click=|s:&mut Studio,p:egui::Pos2|{let event=|pressed|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};render(s,vec![egui::Event::PointerMoved(p),event(true)]);render(s,vec![event(false)]);};
        render(&mut s,vec![]);
        let combo=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("instance-mode-combo-test"))).unwrap().center();
        click(&mut s,combo);render(&mut s,vec![]);
        let option=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("instance-mode-grid-test"))).unwrap().center();
        click(&mut s,option);let l=s.layer().unwrap();
        assert_eq!(l.modifiers[1].id,"array-1");assert_eq!(l.modifiers[1].kind,"grid");assert!(matches!(l.modifiers[1].node,Some(Node::Grid{rows:2})));
        assert_eq!(mograph::source(&l),Some(&Source::Layer("solid-blue".into())));
        assert_eq!(s.session.revision(),before.revision+1);let after=s.session.snapshot().document;
        assert_eq!(aetherflow_headless::document::Document::parse(&after.serialize().unwrap()).unwrap(),after);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before.document);
    }
    #[test]
    fn mograph_modifier_header_toggles_direct_card_without_document_change(){
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let mut d=editor::blank();
        let owner=aetherflow_headless::mograph::create(&mut d,aetherflow_headless::mograph::Source::Layer("solid-blue".into())).unwrap();
        s.apply(vec![Command::ReplaceDocument{document:d}]);s.select_layer(&owner);
        let prior=s.session.snapshot();let ctx=egui::Context::default();
        for theme in [egui::Theme::Dark,egui::Theme::Light]{ctx.style_mut_of(theme,|style|style.animation_time=0.);}
        let render=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(750.,1400.))),events,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_controls_in_properties_card(ui,&l);});
        let label=|out:&egui::FullOutput,text:&str|out.shapes.iter().find_map(|shape|if let egui::Shape::Text(t)=&shape.shape{(t.galley.text()==text).then_some(t.pos+t.galley.size()*0.5)}else{None});
        let a=render(&mut s,vec![]);assert!(label(&a,"Controls").is_none());assert!(label(&a,"Inherit source animation").is_none());
        let header=label(&a,"⠿ array").unwrap();assert!(label(&a,"Copies (including original)").is_some());
        let button=|pressed|egui::Event::PointerButton{pos:header,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        render(&mut s,vec![egui::Event::PointerMoved(header),button(true)]);render(&mut s,vec![button(false)]);
        let collapsed=render(&mut s,vec![]);assert!(label(&collapsed,"Copies (including original)").is_none());assert!(label(&collapsed,"⠿ array").is_some());
        assert_eq!(s.session.revision(),prior.revision);assert_eq!(s.session.snapshot().document,prior.document);
        render(&mut s,vec![egui::Event::PointerMoved(header),button(true)]);render(&mut s,vec![button(false)]);
        assert!(label(&render(&mut s,vec![]),"Copies (including original)").is_some());
        assert_eq!(s.session.snapshot().document,prior.document);
    }
    #[test]
    fn drag_modifier_header_reorders_and_undo_restores_stack() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = s.session.snapshot().document;
        doc.required_features.push("layer-modifiers.v1".into());
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == s.selected)
            .unwrap()
            .modifiers = vec![
            Modifier::new("transform", "first".into()),
            Modifier::new("wiggle", "second".into()),
        ];
        s.apply(vec![Command::ReplaceDocument { document: doc }]);
        let ctx = egui::Context::default();
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            ctx.style_mut_of(theme, |style| style.animation_time = 0.);
        }
        let run = |s: &mut Studio, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 1800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let layer = s.layer().unwrap();
                    s.modifier_controls(ui, &layer);
                },
            );
            out.textures_delta.clear();
            out
        };
        let label = |out: &egui::FullOutput, text: &str| {
            out.shapes.iter().find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    (t.galley.text() == text).then_some(t.pos + t.galley.size() * 0.5)
                } else {
                    None
                }
            })
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let initial = run(&mut s, vec![]);
        let header = label(&initial, "Modifiers (2)").unwrap();
        run(
            &mut s,
            vec![egui::Event::PointerMoved(header), button(header, true)],
        );
        run(&mut s, vec![button(header, false)]);
        let open = run(&mut s, vec![]);
        let a = label(&open, "⠿ transform").unwrap();
        // Drop in the controls body, not just on the name text.
        let b = label(&open, "⠿ wiggle").unwrap() + egui::vec2(0., 45.);
        let hover = run(&mut s, vec![egui::Event::PointerMoved(a)]);
        assert_eq!(hover.platform_output.cursor_icon, egui::CursorIcon::Grab);
        run(&mut s, vec![egui::Event::PointerMoved(a), button(a, true)]);
        run(
            &mut s,
            vec![egui::Event::PointerMoved(a + egui::vec2(10., 10.))],
        );
        run(&mut s, vec![egui::Event::PointerMoved(b)]);
        run(&mut s, vec![button(b, false)]);
        assert_eq!(s.layer().unwrap().modifiers[0].id, "second");
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.layer().unwrap().modifiers[0].id, "first");
    }
    #[test]
    fn mograph_node_creation_reuses_timeline_and_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.select_layer("solid-blue");
        let before = s.session.snapshot().document;
        let ctx = egui::Context::default();
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            ctx.style_mut_of(theme, |style| style.animation_time = 0.);
        }
        let run = |s: &mut Studio, events: Vec<egui::Event>| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,1000.))),
                    events,
                    ..Default::default()
                },
                |ui| s.composition_nodes(ui),
            )
        };
        let click = |s:&mut Studio,text:&str| {
            let out=run(s,vec![]);
            let pos=out.shapes.iter().find_map(|paint|{
                if let egui::Shape::Text(t)=&paint.shape{
                    (t.galley.text()==text).then_some(t.pos+t.galley.size()*0.5)
                }else{None}
            }).unwrap_or_else(||panic!("missing control {text}"));
            for pressed in [true,false]{
                run(s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{
                    pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default(),
                }]);
            }
        };
        run(&mut s,vec![]);
        click(&mut s,"+ MoGraph from layer");
        let created=s.layer().unwrap();
        assert_eq!(aetherflow_headless::mograph::source(&created),
            Some(&aetherflow_headless::mograph::Source::Layer("solid-blue".into())),"{}",s.status);
        assert_eq!(created.modifiers[1].kind,"array");
        assert_eq!(s.session.shared_document().composition().layer_order.last(),Some(&created.id));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document,before);
    }
}


#[cfg(test)]
mod instance_array_numeric_draft_tests{
    use super::*;
    #[test]
    fn actual_static_array_x_inspector_draft_pointer_changes_native_placements_one_undo(){
        use aetherflow_headless::{mograph3d,parenting3d};
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let base=std::env::var_os("AF_GEOMETRY_INSPECTION_HEAVY").map(|p|aetherflow_headless::storage::open(std::path::Path::new(&p)).unwrap()).unwrap_or_else(editor::blank);
        let(d,source)=aetherflow_headless::primitives::add(&base,"cube").unwrap();let(d,owner)=mograph3d::create(&d,&source).unwrap();s.replace_project(d);s.select_layer(&owner);
        let before=s.session.snapshot();let layer=s.layer().unwrap();let time=s.time();let baseline=mograph3d::plan(&before.document,&owner,time,parenting3d::IDENTITY).unwrap();
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1500.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"array-1");});};
        draw(&mut s,vec![]);draw(&mut s,vec![]);
        let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("instance-array-x-draft-test","array-1")))).unwrap().center();
        let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
        draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);
        let mut timings=vec![];let mut current=p;let mut seen=vec![];
        for i in 1..=10{
            current=p+egui::vec2(i as f32*6.,0.);let start=Instant::now();draw(&mut s,vec![egui::Event::PointerMoved(current)]);timings.push(start.elapsed().as_secs_f64()*1000.);
            assert_eq!(s.session.revision(),before.revision,"gesture draft never commits");
            if let Some(value)=s.instance_array_draft_value(&owner,"array-1","x"){seen.push(value);}
        }
        assert!(seen.len()>3&&seen.first()!=seen.last());assert!(s.gizmo_active());
        let shown=s.gizmo_candidate(&layer,&ctx);let mut candidate=before.document.clone();*candidate.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap()=shown;
        candidate.validate().unwrap();let planned=mograph3d::plan(&candidate,&owner,time,parenting3d::IDENTITY).unwrap();assert_ne!(baseline.placements.iter().map(|p|p.world).collect::<Vec<_>>(),planned.placements.iter().map(|p|p.world).collect::<Vec<_>>());
        let release=Instant::now();draw(&mut s,vec![button(current,false)]);s.reconcile_inspector_object_drag(&ctx,true);
        let release_ms=release.elapsed().as_secs_f64()*1000.;let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1);assert!(!s.gizmo_active());assert_eq!(after.document,candidate);assert_eq!(aetherflow_headless::storage::parse_project(&after.document.serialize().unwrap()).unwrap(),after.document);
        s.history(false);assert_eq!(s.session.document(),&before.document);s.history(true);assert_eq!(s.session.document(),&after.document);
        eprintln!("INSTANCE X DRAFT pointer wall ms {:?}; release one commit {:.3}ms, native placement {}->{}",timings,release_ms,baseline.placements.len(),planned.placements.len());
    }
    #[test]
    fn actual_static_instance_distribution_multiple_fields_share_one_draft_and_undo(){
        use aetherflow_headless::{mograph::{self,Node},mograph3d,parenting3d,primitives};
        for (mode,property) in [("array","y"),("array","z"),("array","$copies"),("grid","x"),("grid","y"),("grid","$rows"),("grid","$copies"),("surface","$copies"),("surface","$seed")] {
            let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
            let(d,source)=primitives::add(&editor::blank(),"cube").unwrap();let(d,target)=primitives::add(&d,"cube").unwrap();
            let(mut d,owner)=mograph3d::create(&d,&source).unwrap();editor::feature(&mut d,mograph::UNIFIED_INSTANCE_FEATURE);
            let m=&mut d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1];
            m.kind=mode.into();m.copies=3;m.node=match mode{"grid"=>Some(Node::Grid{rows:2}),"surface"=>Some(Node::Surface{layer:target}),_=>None};
            d.validate().unwrap();s.replace_project(d);s.select_layer(&owner);
            let before=s.session.snapshot();let time=s.time();let layer=s.layer().unwrap();
            let baseline=mograph3d::plan(&before.document,&owner,time,parenting3d::IDENTITY).unwrap();
            let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
            let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1500.));
            let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"array-1");});};
            draw(&mut s,vec![]);draw(&mut s,vec![]);
            let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("instance-numeric-draft-test","array-1",property)))).unwrap().center();
            let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
            draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true)]);
            let mut current=p;let mut seen=vec![];
            for i in 1..=6{
                current=p+egui::vec2(i as f32*if property.starts_with("$"){15.}else{3.},0.);draw(&mut s,vec![egui::Event::PointerMoved(current)]);
                assert_eq!(s.session.revision(),before.revision,"{mode} {property} held gesture never commits");
                if let Some(value)=s.instance_array_draft_value(&owner,"array-1",property){seen.push(value);}
            }
            assert!(seen.len()>2&&seen.first()!=seen.last(),"{mode} {property}: {seen:?}");assert!(s.gizmo_active());
            let shown=s.gizmo_candidate(&layer,&ctx);let mut candidate=before.document.clone();*candidate.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap()=shown;
            candidate.validate().unwrap();let planned=mograph3d::plan(&candidate,&owner,time,parenting3d::IDENTITY).unwrap();
            assert_ne!(baseline.placements.iter().map(|p|p.world).collect::<Vec<_>>(),planned.placements.iter().map(|p|p.world).collect::<Vec<_>>(),"{mode} {property}");
            draw(&mut s,vec![button(current,false)]);s.reconcile_inspector_object_drag(&ctx,true);
            let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1,"{mode} {property}");assert!(!s.gizmo_active());assert_eq!(after.document,candidate);
            assert_eq!(aetherflow_headless::storage::parse_project(&after.document.serialize().unwrap()).unwrap(),after.document);
            s.history(false);assert_eq!(s.session.document(),&before.document);s.history(true);assert_eq!(s.session.document(),&after.document);
            eprintln!("INSTANCE {mode} {property}: held values {seen:?}; placement {}→{}; one commit/undo/reopen",baseline.placements.len(),planned.placements.len());
        }
    }

    #[test]
    fn actual_matrix_depth_and_z_spacing_native_pointer_drafts_undo_reopen(){
        use aetherflow_headless::{mograph::{self,Node},mograph3d,parenting3d,primitives};
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let(d,source)=primitives::add(&editor::blank(),"cube").unwrap();let(mut d,owner)=mograph3d::create(&d,&source).unwrap();
        let m=&mut d.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap().modifiers[1];m.kind="grid".into();m.node=Some(Node::Grid{rows:2});m.copies=2;m.values.insert("x".into(),25.);m.values.insert("y".into(),30.);
        d.validate().unwrap();s.replace_project(d);s.select_layer(&owner);
        let ctx=egui::Context::default();ctx.all_styles_mut(|style|style.animation_time=0.);
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,1500.));
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),focused:true,events,..Default::default()},|ui|{let l=s.layer().unwrap();s.modifier_node_inspector(ui,&l,"array-1");});};
        let baseline=s.session.snapshot();
        for property in ["$depth","z"]{
            draw(&mut s,vec![]);draw(&mut s,vec![]);
            let before=s.session.snapshot();let time=s.time();let layer=s.layer().unwrap();
            let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("instance-numeric-draft-test","array-1",property)))).unwrap().center();
            let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
            draw(&mut s,vec![egui::Event::PointerMoved(p)]);draw(&mut s,vec![button(p,true)]);
            let mut current=p;let mut seen=vec![];
            for i in 1..=5{
                current=p+egui::vec2(i as f32*if property=="$depth"{15.}else{4.},0.);draw(&mut s,vec![egui::Event::PointerMoved(current)]);
                assert_eq!(s.session.revision(),before.revision);if let Some(v)=s.instance_array_draft_value(&owner,"array-1",property){seen.push(v);}
            }
            assert!(seen.len()>2&&seen.first()!=seen.last(),"{property}: {seen:?}");
            let mut candidate=before.document.clone();*candidate.composition_mut().layers.iter_mut().find(|l|l.id==owner).unwrap()=s.gizmo_candidate(&layer,&ctx);editor::feature(&mut candidate,mograph::MATRIX_3D_FEATURE);
            candidate.validate().unwrap();let a=mograph3d::plan(&before.document,&owner,time,parenting3d::IDENTITY).unwrap();let b=mograph3d::plan(&candidate,&owner,time,parenting3d::IDENTITY).unwrap();
            assert_ne!(a.placements.iter().map(|p|p.world).collect::<Vec<_>>(),b.placements.iter().map(|p|p.world).collect::<Vec<_>>());
            if property=="$depth"{assert!(b.placements.len()>a.placements.len());assert_eq!(candidate.composition().layers.iter().find(|l|l.id==owner).unwrap().modifiers[1].value("z",time).unwrap(),100.);}
            draw(&mut s,vec![button(current,false)]);s.reconcile_inspector_object_drag(&ctx,true);let after=s.session.snapshot();
            assert_eq!(after.revision,before.revision+1);assert_eq!(after.document,candidate);
            assert_eq!(aetherflow_headless::storage::parse_project(&after.document.serialize().unwrap()).unwrap(),after.document);
            s.history(false);assert_eq!(s.session.document(),&before.document);s.history(true);assert_eq!(s.session.document(),&after.document);
            eprintln!("MATRIX {property} actual pointer values {seen:?}, placements {}→{}, one commit/Undo/reopen",a.placements.len(),b.placements.len());
        }
        s.history(false);s.history(false);assert_eq!(s.session.document(),&baseline.document);
    }

}
#[cfg(test)]
mod placement_open_route_tests{
    use super::*;
    use aetherflow_headless::{mograph,mograph3d,workflows as wf};
    #[test]
    fn actual_3d_placements_properties_button_creates_one_native_workflow_and_opens_bound_controller(){
        let(tx,_)=std::sync::mpsc::sync_channel(1);let(_,rx)=std::sync::mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        let(d,source)=aetherflow_headless::starter::default_cube().unwrap();s.replace_project(d);
        s.select_layer(&source);
        s.authoring.nodes.open=false;s.ux.prefs.hidden_panels.insert("Node Editor".into());s.ux.prefs.collapsed_panels.insert("Node Editor".into());
        s.ux.selected_panel="Timeline".into();s.ux.viewer_focus="Timeline".into();
        let before=s.session.snapshot();let old_source=before.document.composition().layers.iter().find(|l|l.id==source).unwrap().clone();
        let ctx=egui::Context::default();let screen=egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(720.,600.));
        let draw=|s:&mut Studio,events|{
            let _=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|root|{
                egui::CentralPanel::default().show(root,|ui|{let doc=s.session.shared_document();let l=doc.composition().layers.iter().find(|l|l.id==source).unwrap();s.mograph_controls(ui,&doc,l);});
            });
        };
        draw(&mut s,vec![]);
        let p=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("create-3d-mograph-placements-test"))).unwrap().center();
        let events=|pressed|vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}];
        draw(&mut s,vec![egui::Event::PointerMoved(p)]);draw(&mut s,events(true));draw(&mut s,events(false));
        let after=s.session.snapshot();assert_eq!(after.revision,before.revision+1);
        assert_eq!(after.document.compositions.len(),before.document.compositions.len());
        assert_eq!(after.document.composition().layers.len(),before.document.composition().layers.len()+1);
        assert_eq!(after.document.composition().layers.iter().find(|l|l.id==source),Some(&old_source));
        let actual=after.document.composition().layers.iter().find(|l|l.id==s.selected).unwrap();
        assert!(matches!(mograph::source(actual),Some(mograph::Source::Mesh(id))if id==&source));
        let owner=actual.id.clone();assert!(mograph3d::plan(&after.document,&owner,s.time(),aetherflow_headless::parenting3d::IDENTITY).is_ok());
        let state=&s.authoring.nodes.workflows;let w_id=state.active.clone();let node_id=state.selected.clone().unwrap();assert_eq!(s.ux.selected_panel,"Node Editor");
        assert!(s.authoring.nodes.open&&!s.ux.prefs.hidden_panels.contains("Node Editor")&&!s.ux.prefs.collapsed_panels.contains("Node Editor"));
        assert!(!state.legacy&&state.attached_mograph.is_none());
        let book=wf::read(&after.document).unwrap();let w=book.workflows.iter().find(|w|w.id==w_id).unwrap();let n=w.nodes.iter().find(|n|n.id==node_id).unwrap();
        assert!(n.object_mesh_instances);assert_eq!(n.object_layer.as_deref(),Some(owner.as_str()));
        assert_eq!(book.workflows.len(),wf::read(&before.document).unwrap().workflows.len()+1);
        let gctx=egui::Context::default();let _=gctx.run_ui(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1450.,780.))),..Default::default()},|root|{egui::CentralPanel::default().show(root,|ui|s.node_editor(ui));});
        assert!(s.authoring.nodes.workflows.canvas_drop.is_some());
        assert_eq!(s.session.revision(),after.revision);
        // Explicit reopen of this exact controller reuses its graph and adds no Undo.
        s.open_mograph_workflow_template(&owner);assert_eq!(s.authoring.nodes.workflows.active,w_id);assert_eq!(s.session.snapshot().document,after.document);assert_eq!(s.session.revision(),after.revision);
        // Ordinary layer selection must not open a different graph or add history.
        s.ux.selected_panel="Timeline".into();s.select_layer(&source);assert_eq!(s.ux.selected_panel,"Timeline");assert_eq!(s.authoring.nodes.workflows.active,w_id);assert_eq!(s.session.revision(),after.revision);
        let reopened=Document::parse(&after.document.serialize().unwrap()).unwrap();assert_eq!(reopened,after.document);
        let(reused,id)=aetherflow_headless::mograph_workflow::attach_template(&reopened,&owner).unwrap();assert_eq!(id,w_id);assert_eq!(reused,reopened);
        s.history(false);assert_eq!(s.session.snapshot().document,before.document);
        s.history(true);assert_eq!(s.session.snapshot().document,after.document);
    }
}
