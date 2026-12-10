use super::*;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
#[derive(Clone)]
struct CanonicalEffectDrag {
    session_id: u64,
    revision: u64,
    layer_id: String,
    effect_index: usize,
    effect_id: Option<String>,
}
#[derive(Clone)]
pub struct GraphNodeDrag {
    pub session: u64,
    pub revision: u64,
    pub composition: String,
    pub primary: String,
    pub original: BTreeMap<String, [f32; 2]>,
    pub positions: BTreeMap<String, [f32; 2]>,
}
#[derive(Default)]
pub struct State {
    pub workflows: workflows_ui::State,
    pub composition: bool,
    pub selected_effect: Option<usize>,
    pub graph_connection: Option<String>,
    pub graph_selected: Option<String>,
    /// Transient graph selection, scoped by `graph_context`; the primary node
    /// remains `graph_selected` for existing inspector/navigation callers.
    pub graph_selection: BTreeSet<String>,
    pub graph_drag: Option<GraphNodeDrag>,
    /// Effective positions for undo/redo when older layouts still came from
    /// user preferences instead of the graph document.
    pub graph_layout_history: BTreeMap<(u64, String, usize), BTreeMap<String, [f32; 2]>>,
    pub graph_layout_history_cursor: Option<(u64, String, usize)>,
    pub graph_context: Option<(u64, String)>,
    /// Workflow nodes copied from the active node graph, independent of the
    /// layer/effect clipboard used by the timeline and Inspector.
    pub workflow_clipboard: Option<(
        u64,
        String,
        Vec<aetherflow_headless::workflows::Node>,
        usize,
    )>,
    pub open: bool,
    pub connection: Option<usize>,
    pub context: Option<(u64, String)>,
}
impl State {
    pub(super) fn select_graph_node(&mut self, id: &str, modifiers: egui::Modifiers) {
        if modifiers.command {
            if !self.graph_selection.remove(id) {
                self.graph_selection.insert(id.to_owned());
            }
        } else if modifiers.shift {
            self.graph_selection.insert(id.to_owned());
        } else {
            self.graph_selection.clear();
            self.graph_selection.insert(id.to_owned());
        }

        if self.graph_selection.contains(id) {
            self.graph_selected = Some(id.to_owned());
        } else {
            self.graph_selected = self.graph_selection.iter().next().cloned();
        }
    }

    pub(super) fn set_graph_selection(
        &mut self,
        primary: Option<String>,
        selection: BTreeSet<String>,
    ) {
        self.graph_selection = selection;
        self.graph_selected = primary
            .filter(|id| self.graph_selection.contains(id))
            .or_else(|| self.graph_selection.iter().next().cloned());
    }
}
impl Studio {
    fn select_canonical_effect(
        &mut self,
        layer_id: &str,
        effects: &[aetherflow_headless::document::Effect],
        index: usize,
        modifiers: egui::Modifiers,
    ) {
        if self.selected != layer_id {
            self.select_layer(layer_id);
        }
        if modifiers.command || modifiers.ctrl {
            if !self.authoring.effect_selection.remove(&index) {
                self.authoring.effect_selection.insert(index);
            }
        } else if modifiers.shift {
            self.authoring.effect_selection.insert(index);
        } else {
            self.authoring.effect_selection.clear();
            self.authoring.effect_selection.insert(index);
            self.authoring.effect_selection_ids.remove(layer_id);
        }
        let selected_ids = self
            .authoring
            .effect_selection
            .iter()
            .filter_map(|selected| effects.get(*selected).and_then(|effect| effect.id.clone()))
            .collect();
        self.authoring
            .effect_selection_ids
            .insert(layer_id.to_owned(), selected_ids);
        self.authoring.effect_context = Some((
            self.session.session_id(),
            layer_id.to_owned(),
            effects.len(),
        ));
        self.authoring.nodes.selected_effect = self
            .authoring
            .effect_selection
            .contains(&index)
            .then_some(index)
            .or_else(|| self.authoring.effect_selection.iter().next().copied());
        self.authoring.inline_effect_focus = true;
        self.authoring.selected_keys.clear();
        self.ux.effects_open = true;
        self.ux.prefs.hidden_panels.remove("Effects");
    }

    pub(super) fn legacy_node_editor(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.authoring.nodes.composition,
                false,
                "Layer Effects",
            );
            ui.selectable_value(
                &mut self.authoring.nodes.composition,
                true,
                "Composition Graph",
            );
        });
        if self.authoring.nodes.composition {
            self.composition_nodes(ui);
            return;
        }
        let Some(layer) = self.layer() else {
            ui.label("Select a layer to view its effect nodes.");
            return;
        };
        let context = (self.session.snapshot().session_id, layer.id.clone());
        if self.authoring.nodes.context.as_ref() != Some(&context) {
            self.authoring.nodes.connection = None;
            self.authoring.nodes.selected_effect = None;
            self.authoring.nodes.context = Some(context);
            egui::DragAndDrop::take_payload::<CanonicalEffectDrag>(ui.ctx());
        }
        ui.horizontal(|ui| {
            ui.menu_button("Add effect", |ui| self.effects_system_menu(ui));
        });
        let mut reorder_boundary = None;
        let mut toggle = None;
        egui::Frame::new()
            .fill(Color32::from_rgb(35, 38, 49))
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(format!("Layer: {}", layer.name)).strong());
            });
        egui::ScrollArea::vertical()
            .max_height(ui.available_height().clamp(0.0, 420.0))
            .show(ui, |ui| {
                for (index, effect) in layer.effects.iter().enumerate() {
                    let stable_key = effect
                        .id
                        .clone()
                        .unwrap_or_else(|| format!("legacy-index-{index}"));
                    let selected = self.authoring.effect_selection.contains(&index);
                    let row = egui::Frame::new()
                        .fill(if selected {
                            Color32::from_rgb(54, 62, 76)
                        } else {
                            Color32::from_rgb(27, 30, 37)
                        })
                        .stroke(egui::Stroke::new(1.0, Color32::from_rgb(62, 68, 78)))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(5, 3))
                        .show(ui, |ui| {
                            ui.push_id(("canonical-effect", &layer.id, stable_key), |ui| {
                                ui.horizontal(|ui| {
                                    let handle = ui.add(
                                        egui::Label::new("⠿").sense(egui::Sense::click_and_drag()),
                                    );
                                    let handle = handle
                                        .on_hover_text("Drag to reorder the canonical layer stack")
                                        .on_hover_cursor(egui::CursorIcon::Grab);
                                    if handle.drag_started()
                                        && !self.authoring.effect_selection.contains(&index)
                                    {
                                        self.select_canonical_effect(
                                            &layer.id,
                                            &layer.effects,
                                            index,
                                            ui.input(|input| input.modifiers),
                                        );
                                    }
                                    handle.dnd_set_drag_payload(CanonicalEffectDrag {
                                        session_id: self.session.session_id(),
                                        revision: self.session.revision(),
                                        layer_id: layer.id.clone(),
                                        effect_index: index,
                                        effect_id: effect.id.clone(),
                                    });
                                    let title =
                                        aetherflow_headless::effects::display_name(&effect.kind);
                                    let name = ui.selectable_label(selected, title);
                                    if name.clicked() {
                                        self.select_canonical_effect(
                                            &layer.id,
                                            &layer.effects,
                                            index,
                                            ui.input(|input| input.modifiers),
                                        );
                                    }
                                    let mut enabled = effect.enabled;
                                    if ui.checkbox(&mut enabled, "Enabled").changed() {
                                        toggle = Some((index, enabled));
                                    }
                                });
                            });
                        })
                        .response;

                    let clipped_row = row.rect.intersect(ui.clip_rect());
                    let valid_drag_target = egui::DragAndDrop::payload::<CanonicalEffectDrag>(
                        ui.ctx(),
                    )
                    .is_some_and(|payload| {
                        payload.session_id == self.session.session_id()
                            && payload.revision == self.session.revision()
                            && payload.layer_id == layer.id
                            && layer
                                .effects
                                .get(payload.effect_index)
                                .is_some_and(|source| source.id == payload.effect_id)
                            && payload.effect_index != index
                    });
                    if valid_drag_target {
                        if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
                            if clipped_row.contains(pointer) {
                                let after = pointer.y >= row.rect.center().y;
                                let boundary = index + usize::from(after);
                                let y = if after {
                                    row.rect.bottom()
                                } else {
                                    row.rect.top()
                                };
                                ui.painter().hline(
                                    row.rect.x_range(),
                                    y,
                                    egui::Stroke::new(2.0, Color32::WHITE),
                                );
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                if ui.input(|input| input.pointer.any_released()) {
                                    egui::DragAndDrop::take_payload::<CanonicalEffectDrag>(
                                        ui.ctx(),
                                    );
                                    reorder_boundary = Some(boundary);
                                }
                            }
                        }
                    }
                }
            });
        if ui.input(|input| input.pointer.any_released())
            && egui::DragAndDrop::payload::<CanonicalEffectDrag>(ui.ctx()).is_some()
        {
            egui::DragAndDrop::take_payload::<CanonicalEffectDrag>(ui.ctx());
        }
        egui::Frame::new()
            .fill(Color32::from_rgb(35, 38, 49))
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.small("Output");
            });
        if let Some(index) = self
            .authoring
            .nodes
            .selected_effect
            .filter(|index| *index < layer.effects.len())
        {
            let label = aetherflow_headless::effects::display_name(&layer.effects[index].kind);
            ui.small(format!("Selected in Effects Properties: {label}"));
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.authoring.nodes.connection = None;
            egui::DragAndDrop::take_payload::<CanonicalEffectDrag>(ui.ctx());
        }
        if let Some(boundary) = reorder_boundary {
            self.reorder_effect_selection(boundary);
            self.authoring.nodes.selected_effect =
                self.authoring.effect_selection.iter().next().copied();
            return;
        }
        if toggle.is_some() {
            let mut doc = self.session.snapshot().document;
            let (changed, assigned_effect_ids) = {
                let target_layer = doc
                    .composition_mut()
                    .layers
                    .iter_mut()
                    .find(|l| l.id == layer.id)
                    .unwrap();
                let mut changed = false;
                if let Some((index, enabled)) = toggle {
                    if let Some(effect) = target_layer.effects.get_mut(index) {
                        changed |= effect.enabled != enabled;
                        effect.enabled = enabled;
                    }
                }
                let assigned_ids = changed && editor::ensure_effect_ids(target_layer);
                (changed, assigned_ids)
            };
            if !changed {
                return;
            }
            if assigned_effect_ids {
                aetherflow_headless::editor::feature(&mut doc, "effect-identities.v1");
            }
            self.replace_project(doc);
        }
    }
}

#[cfg(test)]
fn connect_effects(
    effects: &mut Vec<aetherflow_headless::document::Effect>,
    from: usize,
    target: usize,
) -> bool {
    if target == 0 || target > effects.len() || from > effects.len() || from == target {
        return false;
    }
    let item = effects.remove(target - 1);
    let after = if from == 0 {
        0
    } else if from > target {
        from - 1
    } else {
        from
    };
    effects.insert(after, item);
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    fn draw_lane(
        studio: &mut Studio,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700., 560.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| studio.legacy_node_editor(ui));
            },
        );
        let positions = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some((text.galley.text().to_owned(), text.pos + egui::vec2(5., 5.)))
                } else {
                    None
                }
            })
            .collect();
        output.textures_delta.clear();
        positions
    }

    fn lane_studio() -> (Studio, crate::ExampleGpuEffectsTestGuard) {
        let gpu_effects = crate::enable_example_gpu_effects_for_tests();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == studio.selected)
            .unwrap();
        layer.effects = ["exposure", "invert"]
            .into_iter()
            .map(aetherflow_headless::effects::new_effect)
            .collect();
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        studio.replace_project(doc);
        (studio, gpu_effects)
    }

    fn pointer_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn canonical_effect_row_selects_shared_properties_without_document_mutation() {
        let (mut studio, _gpu_effects) = lane_studio();
        let ctx = egui::Context::default();
        let layer_id = studio.selected.clone();
        let before = studio.session.snapshot().document;
        let before_pixels = render::at_frame(&before, 0).unwrap().pixels;
        let history = studio.session.history().current;
        let labels = draw_lane(&mut studio, &ctx, vec![]);
        let point = labels
            .iter()
            .find(|(label, _)| label == "Invert")
            .unwrap()
            .1;
        for pressed in [true, false] {
            draw_lane(
                &mut studio,
                &ctx,
                vec![
                    egui::Event::PointerMoved(point),
                    pointer_button(point, pressed),
                ],
            );
        }

        assert_eq!(studio.session.snapshot().document, before);
        assert_eq!(studio.session.history().current, history);
        assert_eq!(studio.authoring.effect_selection, [1].into_iter().collect());
        assert_eq!(studio.authoring.nodes.selected_effect, Some(1));
        assert!(studio.authoring.inline_effect_focus);
        assert!(studio.ux.effects_open);
        assert_eq!(
            render::at_frame(&studio.session.snapshot().document, 0)
                .unwrap()
                .pixels,
            before_pixels
        );
        assert!(studio.layer().unwrap().effects[1].id.is_none());
        assert!(studio.authoring.effect_selection_ids[&layer_id].is_empty());
    }

    #[test]
    fn canonical_effect_drag_reorders_one_undoable_stack_transaction() {
        let (mut studio, _gpu_effects) = lane_studio();
        let ctx = egui::Context::default();
        let original = studio.session.snapshot().document;
        let original_history = studio.session.history().current;
        let positions = draw_lane(&mut studio, &ctx, vec![]);
        let mut handles = positions
            .iter()
            .filter(|(label, _)| label == "⠿")
            .map(|(_, point)| *point)
            .collect::<Vec<_>>();
        handles.sort_by(|a, b| a.y.total_cmp(&b.y));
        assert_eq!(handles.len(), 2);
        let target = positions
            .iter()
            .find(|(label, _)| label == "Exposure")
            .unwrap()
            .1;
        draw_lane(
            &mut studio,
            &ctx,
            vec![
                egui::Event::PointerMoved(handles[1]),
                pointer_button(handles[1], true),
            ],
        );
        draw_lane(
            &mut studio,
            &ctx,
            vec![egui::Event::PointerMoved(target - egui::vec2(0., 2.))],
        );
        draw_lane(
            &mut studio,
            &ctx,
            vec![
                egui::Event::PointerMoved(target - egui::vec2(0., 2.)),
                pointer_button(target - egui::vec2(0., 2.), false),
            ],
        );

        assert_eq!(
            studio
                .layer()
                .unwrap()
                .effects
                .iter()
                .map(|effect| effect.kind.as_str())
                .collect::<Vec<_>>(),
            ["invert", "exposure"]
        );
        assert!(studio
            .layer()
            .unwrap()
            .effects
            .iter()
            .all(|effect| effect.id.is_some()));
        assert_eq!(studio.session.history().current, original_history + 1);
        studio.history(false);
        assert_eq!(studio.session.snapshot().document, original);
    }

    #[test]
    fn node_connection_reorders_rendering_and_undo_restores() {
        let _gpu_effects = crate::enable_example_gpu_effects_for_tests();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        s.apply_effect_to_selection("gradient");
        s.apply_effect_to_selection("invert");
        let before = s.session.snapshot().document;
        let frame = render::at_frame(&before, 0).unwrap();
        let mut next = before.clone();
        let effects = &mut next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == s.selected)
            .unwrap()
            .effects;
        assert!(connect_effects(effects, 0, 2));
        assert_eq!(effects[0].kind, "invert");
        assert_eq!(effects[1].kind, "gradient");
        let unchanged = effects.clone();
        assert!(!connect_effects(effects, 1, 1));
        assert_eq!(*effects, unchanged);
        s.replace_project(next);
        assert!(
            render::at_frame(&s.session.snapshot().document, 0)
                .unwrap()
                .pixels
                != frame.pixels
        );
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
}
