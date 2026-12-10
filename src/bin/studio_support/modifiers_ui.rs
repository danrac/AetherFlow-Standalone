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
impl Studio {
    pub(super) fn modifier_controls(&mut self, ui: &mut egui::Ui, layer: &Layer) {
        egui::CollapsingHeader::new(format!("Modifiers ({})",layer.modifiers.len())).id_salt((&layer.id,"modifiers")).show(ui,|ui| {
            if layer.camera.is_some() || layer.light.is_some() || layer.matte.is_some() || layer.effects.iter().any(|e|e.kind=="roto_brush") {
                ui.weak("Visual 2D/3D layers supported; cameras, lights, track mattes and Roto cannot use modifiers.");return;
            }
            let mut stack=layer.modifiers.clone();
            let mut changed=false;let mut remove=None;let mut reorder=None;
            ui.menu_button("+ Modifier",|ui| {
                for (kind,label) in [("array","Array / Repeater"),("transform","Transform"),("drift","Drift"),("wiggle","Wiggle")] {
                    if ui.button(label).clicked() {
                        let mut n=1;while stack.iter().any(|m|m.id==format!("modifier-{n}")) {n+=1;}
                        stack.push(Modifier::new(kind,format!("modifier-{n}")));changed=true;ui.close();
                    }
                }
            });
            let time=self.time();
            for (i,m) in stack.iter_mut().enumerate() {
                let card=egui::Frame::new().fill(Color32::from_rgb(28,32,40)).stroke(egui::Stroke::new(1.,Color32::from_rgb(65,70,83))).corner_radius(4).inner_margin(6).show(ui,|ui| {
                ui.push_id((&layer.id,m.id.clone()),|ui| {
                    ui.horizontal(|ui| {
                        changed |= ui.checkbox(&mut m.enabled,"").on_hover_text("Enable modifier").changed();
                        let (rect,handle)=ui.allocate_exact_size(egui::vec2((ui.available_width()-26.).max(40.),24.),egui::Sense::drag());
                        let handle=handle.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag to reorder modifier");
                ui.painter().rect_filled(rect,3.,if handle.hovered() || handle.dragged() {Color32::from_rgb(55,63,72)} else {Color32::from_rgb(36,40,49)});
                        ui.painter().text(rect.left_center()+egui::vec2(6.,0.),egui::Align2::LEFT_CENTER,format!("⠿ {}",m.kind),egui::FontId::proportional(12.),Color32::from_rgb(220,218,232));
                        if handle.dragged() {ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);}
                        handle.dnd_set_drag_payload(ModifierDrag{layer:layer.id.clone(),id:m.id.clone()});
                        if ui.small_button("×").on_hover_text("Remove modifier").clicked(){remove=Some(i);}
                    });
                    egui::CollapsingHeader::new("Controls").default_open(true).show(ui,|ui| {
                        ui.horizontal(|ui| {
                            changed |= ui.selectable_value(&mut m.per_instance,true,"Per Instance").changed();
                            changed |= ui.selectable_value(&mut m.per_instance,false,"Whole Group").changed();
                        });
                        if m.kind=="array" {icons::property_row(ui,"Copies (including original)",|ui| {changed |= ui.add(icons::Number::new(&mut m.copies).range(1..=64)).changed();});}
                        if m.kind=="wiggle" || m.per_instance {
                            icons::property_row(ui,"Seed",|ui| {changed |= ui.add(icons::Number::new(&mut m.seed)).changed();});
                            if m.per_instance {changed |=ui.checkbox(&mut m.shuffle,"Shuffle delay order").changed();}
                        }
                        for (name,label,_,min,max) in PARAMETERS {
                            if aetherflow_headless::modifiers::spatial_parameter(name) && !layer.scene_3d {continue;}
                            if (*name=="frequency" && m.kind!="wiggle") || (*name=="scale" && ["wiggle","drift"].contains(&m.kind.as_str())) || (*name=="delay" && !m.per_instance) {continue;}
                            let label=if m.kind=="drift" && ["x","y","z","rotation","rotationX","rotationY"].contains(name) {format!("{label}/s")} else if layer.scene_3d && *name=="rotation" {"Rotation Z · °".into()} else {label.to_string()};
                            let mut value=m.value(name,time).unwrap_or(0.);
                            let key=m.tracks.iter().find(|t|t.property==*name).and_then(|t|t.keys.iter().position(|k|k.time==time));
                            let toggle=std::cell::Cell::new(false);
                            let edit=icons::property_columns(
                                ui,
                                icons::PROPERTY_ANIMATION_GUTTER,
                                |ui| toggle.set(icons::animation_key(ui, icons::keyframe_icon(key.is_some()), "Add/remove key at playhead; edited animated values are keyed").clicked()),
                                |ui,width| {ui.add_sized([width,icons::PROPERTY_ROW_HEIGHT],egui::Label::new(&label).truncate()).on_hover_text(&label);},
                                |ui| ui.add(icons::Number::new(&mut value).speed(0.1).range(*min..=*max)).changed(),
                            );
                            let toggle=toggle.get();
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
                    });
                });
                });
                let area=card.response.rect.intersect(ui.clip_rect());
                ui.add_space(4.);
                if let Some(payload)=egui::DragAndDrop::payload::<ModifierDrag>(ui.ctx()).filter(|p|p.layer==layer.id && p.id!=m.id) {
                    if ui.input(|i|i.pointer.interact_pos()).is_some_and(|p|area.contains(p)) {
                        let after=layer.modifiers.iter().position(|m|m.id==payload.id).is_some_and(|from|from<i);
                        ui.painter().hline(area.x_range(),if after {area.bottom()} else {area.top()},egui::Stroke::new(2.,Color32::from_rgb(112,140,160)));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        if ui.input(|i|i.pointer.any_released()) {egui::DragAndDrop::take_payload::<ModifierDrag>(ui.ctx());reorder=Some((payload.id.clone(),i));}
                    }
                }
            }
            if let Some(i)=remove {stack.remove(i);changed=true;}
            if let Some((id,b))=reorder {if let Some(a)=stack.iter().position(|m|m.id==id) {let item=stack.remove(a);stack.insert(b,item);changed=true;}}
            if changed {
                let mut doc=self.session.snapshot().document;
                if let Some(l)=doc.composition_mut().layers.iter_mut().find(|l|l.id==layer.id){l.modifiers=stack;}
                if !doc.required_features.iter().any(|f|f=="layer-modifiers.v1"){doc.required_features.push("layer-modifiers.v1".into());}
                if layer.scene_3d {editor::feature(&mut doc,"layer-modifiers-3d.v1");if layer.modifiers.is_empty() && !doc.composition().layers.iter().find(|l|l.id==layer.id).unwrap().modifiers.is_empty(){doc.composition_mut().scene_samples=4;editor::feature(&mut doc,"scene-antialias.v1");}}
                self.apply(vec![Command::ReplaceDocument{document:doc}]);
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
}
