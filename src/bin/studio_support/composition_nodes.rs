use super::*;
use aetherflow_headless::node_graph as graph;

#[derive(Clone)]
struct SelectionSync {
    session: u64,
    composition: String,
    layers: std::collections::BTreeSet<String>,
    primary_layer: String,
    nodes: std::collections::BTreeSet<String>,
    primary_node: Option<String>,
}

#[derive(Clone)]
struct LayerListDrag {
    session: u64,
    revision: u64,
    composition: String,
    layer: String,
}

#[derive(Clone, Default)]
struct CompositionInputNavigation {
    stack: Vec<CompositionInputContext>,
}

#[derive(Clone)]
struct CompositionInputContext {
    parent: String,
    child: String,
    layer: String,
}

#[derive(Clone)]
struct SourceLayerDrag {
    session: u64,
    revision: u64,
    parent: String,
    node: String,
    instance_layer: String,
    source_composition: String,
    layer: String,
}

enum SourceLayerEdit {
    Add {
        node: String,
        instance_layer: String,
        source_composition: String,
        source: String,
        session: u64,
        revision: u64,
        parent: String,
    },
    Reorder {
        node: String,
        instance_layer: String,
        source_composition: String,
        layer: String,
        gap: usize,
        session: u64,
        revision: u64,
        parent: String,
    },
}

struct SourceCompositionBinding<'a> {
    session: u64,
    revision: u64,
    parent: &'a str,
    node: &'a str,
    instance_layer: &'a str,
    source_composition: &'a str,
}

#[derive(Clone, Copy)]
pub(super) struct GraphSceneView {
    pub(super) rect: Rect,
    pub(super) to_global: egui::emath::TSTransform,
    pub(super) min_zoom: f32,
}

fn graph_node_label(node: &graph::Node) -> &'static str {
    match node.kind.as_str() {
        "source" => "Object Input",
        "layer_input" => "Object Input · Layer Processing",
        "composition_stack" => "Timeline Stack",
        "effect" => "Effect",
        "composite" => "Composite",
        "matte" => "Matte Layer",
        "difference_matte" => "Difference Matte",
        "gradient_wipe" => "Gradient Wipe",
        "blend_image" => "Blend",
        "compound_arithmetic" => "Compound Arithmetic",
        "calculations" => "Calculations",
        "stereo_views" => "3D Glasses",
        "compound_blur" => "Compound Blur",
        "vector_blur" => "Vector Blur",
        "texturize" => "Texturize",
        "environment_map" => "Environment Map",
        "color_link" => "Color Link",
        "displacement_map" => "Displacement Map",
        "posterize_time" => "Posterize Time",
        "time_difference" => "Time Difference",
        "echo" => "Echo",
        "temporal_blend" => "Temporal Blend",
        "timewarp" => "Timewarp",
        "output" => "Viewer / Output",
        _ => "Node",
    }
}

fn stack_port_y(index: usize) -> f32 {
    42. + index as f32 * 14.
}

fn graph_node_rect_for(position: [f32; 2], node: &graph::Node, stack_rows: usize) -> Rect {
    let height = if node.kind == "composition_stack" {
        (56. + stack_rows as f32 * 14.).max(88.)
    } else {
        88.
    };
    Rect::from_min_size(
        egui::pos2(position[0], position[1]),
        egui::vec2(
            if node.kind == "composition_stack" {
                190.
            } else {
                165.
            },
            height,
        ),
    )
}

fn graph_bounds(
    g: &graph::Graph,
    positions: &std::collections::BTreeMap<String, [f32; 2]>,
    stack_rows: usize,
) -> Option<Rect> {
    g.nodes
        .iter()
        .filter_map(|node| {
            positions
                .get(&node.id)
                .map(|position| graph_node_rect_for(*position, node, stack_rows))
        })
        .reduce(|bounds, rect| bounds.union(rect))
}

pub(super) fn commit_composition_graph_edit(
    doc: &aetherflow_headless::document::Document,
    composition_id: &str,
    before: &graph::Graph,
    after: &graph::Graph,
) -> Result<aetherflow_headless::document::Document, String> {
    if before == after {
        return Ok(doc.clone());
    }
    let changed_effect_nodes = before
        .nodes
        .iter()
        .filter(|old| {
            after
                .nodes
                .iter()
                .find(|node| node.id == old.id)
                .is_some_and(|new| old.effect != new.effect)
        })
        .count();
    let effect_changes = changed_effect_nodes > 0;
    let effect_edits: Vec<_> = before
        .nodes
        .iter()
        .filter_map(|old| {
            let new = after.nodes.iter().find(|node| node.id == old.id)?;
            if old.effect == new.effect {
                return None;
            }
            Some(
                old.effect
                    .as_ref()
                    .zip(new.effect.as_ref())
                    .map(
                        |(before, after)| aetherflow_headless::workflows::TimelineEffectEdit {
                            graph_node_id: old.id.clone(),
                            before: before.clone(),
                            after: after.clone(),
                        },
                    ),
            )
        })
        .flatten()
        .collect();

    let bridge_book = aetherflow_headless::workflows::timeline_bridges(doc);
    let bridge_owned = match &bridge_book {
        Ok(book) => book
            .bridges
            .iter()
            .any(|bridge| bridge.generated_composition == composition_id),
        Err(error) if effect_changes => {
            return Err(format!("Cannot verify workflow effect ownership: {error}"));
        }
        Err(_) => false,
    };
    if bridge_owned {
        let mut graph_without_effect_or_layout_edits = after.clone();
        for node in &mut graph_without_effect_or_layout_edits.nodes {
            if let Some(old) = before.nodes.iter().find(|old| old.id == node.id) {
                node.effect = old.effect.clone();
                node.position = old.position;
            }
        }
        if graph_without_effect_or_layout_edits != *before {
            return Err("Generated workflow graph structure is source-owned. Edit workflow nodes in the workflow editor instead.".into());
        }
        if effect_changes && effect_edits.len() != changed_effect_nodes {
            return Err("Generated effect mirror changed in an unsupported way; rebuild or reopen the timeline before editing".into());
        }
    }

    let mut candidate = doc.clone();
    graph::store_for_composition(&mut candidate, composition_id, after);
    if !effect_changes || !bridge_owned {
        return Ok(candidate);
    }
    let mut rebuilt = aetherflow_headless::workflows::write_through_timeline_effect(
        &candidate,
        composition_id,
        &effect_edits,
    )?
    .ok_or("Generated effect bridge disappeared while saving the edit")?;
    if let Some(mut rebuilt_graph) = graph::get_for_composition(&rebuilt, composition_id) {
        for node in &mut rebuilt_graph.nodes {
            if let Some(edited) = after.nodes.iter().find(|candidate| candidate.id == node.id) {
                node.position = edited.position;
            }
        }
        graph::store_for_composition(&mut rebuilt, composition_id, &rebuilt_graph);
    }
    Ok(rebuilt)
}

impl Studio {
    fn sync_graph_inputs_to_timeline(&mut self, doc: &Document, graph: &graph::Graph) {
        let mapped = self
            .authoring
            .nodes
            .graph_selection
            .iter()
            .filter_map(|node_id| graph.nodes.iter().find(|node| &node.id == node_id))
            .filter(|node| matches!(node.kind.as_str(), "source" | "layer_input"))
            .filter_map(|node| node.layer.as_deref())
            .filter(|id| doc.composition().layers.iter().any(|layer| layer.id == *id))
            .map(str::to_owned)
            .collect::<std::collections::BTreeSet<_>>();
        if mapped.is_empty() {
            return;
        }
        let ordered = doc
            .composition()
            .layer_order
            .iter()
            .filter(|id| mapped.contains(*id))
            .cloned()
            .collect::<Vec<_>>();
        let primary = self
            .authoring
            .nodes
            .graph_selected
            .as_deref()
            .and_then(|id| graph.nodes.iter().find(|node| node.id == id))
            .filter(|node| matches!(node.kind.as_str(), "source" | "layer_input"))
            .and_then(|node| node.layer.clone())
            .filter(|id| mapped.contains(id))
            .or_else(|| ordered.first().cloned());
        if let Some(primary) = primary {
            self.select_layer(&primary);
            self.ux.selected = mapped;
        }
    }

    fn source_composition_layers(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        binding: SourceCompositionBinding<'_>,
    ) -> Option<SourceLayerEdit> {
        let SourceCompositionBinding {
            session,
            revision,
            parent,
            node,
            instance_layer,
            source_composition,
        } = binding;
        let source = doc
            .compositions
            .iter()
            .find(|composition| composition.id == source_composition)?;
        let source_name = source.name.clone();
        let order = source.layer_order.clone();
        let names: std::collections::BTreeMap<_, _> = source
            .layers
            .iter()
            .map(|layer| (layer.id.clone(), layer.name.clone()))
            .collect();
        let custom_graph = graph::get_for_composition(doc, source_composition)
            .is_some_and(|child_graph| child_graph.enabled);
        ui.separator();
        ui.label(format!("Source composition · {source_name}"));
        ui.small("Shared source: edits here affect every instance of this composition.");
        if custom_graph {
            ui.colored_label(Color32::LIGHT_YELLOW,
                "A custom node graph is enabled. Reordering does not change its wiring; added Object Inputs stay unconnected until wired in the source graph.");
        } else {
            ui.small("Order changes edit this source composition's canonical timeline stack.");
        }
        let drag_id = egui::Id::new(("composition-object-input-stack-drag", session));
        let mut drag = ui
            .ctx()
            .data(|data| data.get_temp::<SourceLayerDrag>(drag_id));
        if drag.as_ref().is_some_and(|payload| {
            payload.session != session
                || payload.parent != parent
                || payload.node != node
                || payload.instance_layer != instance_layer
                || payload.source_composition != source_composition
        }) {
            drag = None;
        }
        let mut pending_gap = None;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 112.),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("object-input-source-layers", source_composition))
                    .max_height(112.)
                    .show(ui, |ui| {
                        for (index, layer_id) in order.iter().rev().enumerate() {
                            let layer_id = layer_id.clone();
                            let Some(name) = names.get(&layer_id) else {
                                continue;
                            };
                            let row = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), 26.),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.label("⠿");
                                        ui.add(egui::Label::new(name).truncate());
                                    },
                                )
                                .response;
                            let row_drag = ui.interact(
                                row.rect,
                                egui::Id::new((
                                    "object-input-source-layer-row",
                                    source_composition,
                                    &layer_id,
                                )),
                                egui::Sense::drag(),
                            );
                            if row_drag.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                            }
                            if row_drag.dragged() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            }
                            if row_drag.drag_started() {
                                drag = Some(SourceLayerDrag {
                                    session,
                                    revision,
                                    parent: parent.into(),
                                    node: node.into(),
                                    instance_layer: instance_layer.into(),
                                    source_composition: source_composition.into(),
                                    layer: layer_id.clone(),
                                });
                            }
                            let clipped = row.rect.intersect(ui.clip_rect());
                            if drag.as_ref().is_some_and(|payload| {
                                payload.parent == parent
                                    && payload.node == node
                                    && payload.instance_layer == instance_layer
                                    && payload.source_composition == source_composition
                            }) {
                                if let Some(pointer) =
                                    ui.input(|input| input.pointer.hover_pos()).filter(|point| {
                                        clipped.contains(*point) && row.rect.contains(*point)
                                    })
                                {
                                    let gap = if pointer.y < row.rect.center().y {
                                        index
                                    } else {
                                        index + 1
                                    };
                                    pending_gap = Some(gap);
                                    let y = if gap == index {
                                        row.rect.top()
                                    } else {
                                        row.rect.bottom()
                                    };
                                    ui.painter().line_segment(
                                        [
                                            egui::pos2(row.rect.left(), y),
                                            egui::pos2(row.rect.right(), y),
                                        ],
                                        egui::Stroke::new(1.5, Color32::WHITE),
                                    );
                                }
                            }
                        }
                    });
            },
        );
        let released = ui.input(|input| input.pointer.any_released());
        let mut edit = None;
        if released {
            if let (Some(payload), Some(gap)) = (drag.take(), pending_gap) {
                if payload.session == session
                    && payload.revision == revision
                    && payload.parent == parent
                    && payload.node == node
                    && payload.instance_layer == instance_layer
                    && payload.source_composition == source_composition
                {
                    edit = Some(SourceLayerEdit::Reorder {
                        node: node.into(),
                        instance_layer: instance_layer.into(),
                        source_composition: source_composition.into(),
                        layer: payload.layer,
                        gap,
                        session,
                        revision,
                        parent: parent.into(),
                    });
                }
            } else {
                drag = None;
            }
        } else if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            drag = None;
        }
        ui.ctx().data_mut(|data| {
            if let Some(payload) = drag {
                data.insert_temp(drag_id, payload);
            } else {
                data.remove::<SourceLayerDrag>(drag_id);
            }
        });
        let mut add_source = None;
        ui.menu_button("Add layer input to source composition", |ui| {
            ui.menu_button("Project Item", |ui| {
                for asset in doc.assets.iter().filter(|asset| asset.kind != "text") {
                    if ui
                        .add_sized(
                            [ui.available_width(), 20.],
                            egui::Button::new(&asset.name).truncate(),
                        )
                        .clicked()
                    {
                        add_source = Some(asset.id.clone());
                        ui.close();
                    }
                }
            });
            ui.menu_button("Composition", |ui| {
                for composition in doc
                    .compositions
                    .iter()
                    .filter(|composition| composition.id != source_composition)
                {
                    if ui
                        .add_sized(
                            [ui.available_width(), 20.],
                            egui::Button::new(&composition.name).truncate(),
                        )
                        .clicked()
                    {
                        add_source = Some(composition.id.clone());
                        ui.close();
                    }
                }
            });
        });
        if let Some(source) = add_source {
            Some(SourceLayerEdit::Add {
                node: node.into(),
                instance_layer: instance_layer.into(),
                source_composition: source_composition.into(),
                source,
                session,
                revision,
                parent: parent.into(),
            })
        } else {
            edit
        }
    }

    pub(super) fn composition_nodes(&mut self, ui: &mut egui::Ui) {
        self.composition_nodes_with_inspector(ui,None,false);
    }
    pub(super) fn composition_nodes_with_inspector(&mut self,ui:&mut egui::Ui,mut inspector:Option<&mut egui::Ui>,scoped:bool){
        let snapshot = self.session.snapshot();
        let mut doc = snapshot.document;
        let mut g = graph::get(&doc).unwrap_or_default();
        let before = g.clone();
        let session_id = snapshot.session_id;
        let revision = snapshot.revision;
        let composition_id = doc.composition().id.clone();
        let history_index = self.session.history().current;
        let history_key = (session_id, composition_id.clone(), history_index);
        if self.authoring.nodes.graph_layout_history_cursor.as_ref() != Some(&history_key) {
            if let Some(positions) = self.authoring.nodes.graph_layout_history.get(&history_key) {
                for (node, position) in positions {
                    self.ux
                        .prefs
                        .node_positions
                        .insert(format!("graph:{composition_id}:{node}"), *position);
                }
            }
            self.authoring.nodes.graph_layout_history_cursor = Some(history_key);
        }
        let navigation_id = egui::Id::new(("composition-input-navigation", session_id));
        let mut navigation = ui
            .ctx()
            .data(|data| data.get_temp::<CompositionInputNavigation>(navigation_id))
            .unwrap_or_default();
        navigation.stack.retain(|entry| {
            doc.compositions.iter().any(|c| c.id == entry.parent)
                && doc.compositions.iter().any(|c| c.id == entry.child)
                && doc
                    .compositions
                    .iter()
                    .find(|c| c.id == entry.parent)
                    .is_some_and(|parent| {
                        parent.layers.iter().any(|layer| {
                            layer.id == entry.layer && layer.source.as_deref() == Some(&entry.child)
                        })
                    })
        });
        let return_parent = navigation
            .stack
            .last()
            .filter(|entry| entry.child == composition_id)
            .map(|entry| entry.parent.clone());
        let context = (session_id, composition_id.clone());
        if self.authoring.nodes.graph_context.as_ref() != Some(&context) {
            if let Some(drag) = self.authoring.nodes.graph_drag.take() {
                for (id, position) in drag.original {
                    self.ux
                        .prefs
                        .node_positions
                        .insert(format!("graph:{}:{}", drag.composition, id), position);
                }
            }
            self.authoring.nodes.graph_context = Some(context);
            self.authoring.nodes.graph_connection = None;
            self.authoring
                .nodes
                .set_graph_selection(None, Default::default());
        }
        let existing_nodes = g
            .nodes
            .iter()
            .map(|node| node.id.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let retained = self
            .authoring
            .nodes
            .graph_selection
            .iter()
            .filter(|id| existing_nodes.contains(id.as_str()))
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        if retained != self.authoring.nodes.graph_selection {
            self.authoring
                .nodes
                .set_graph_selection(self.authoring.nodes.graph_selected.clone(), retained);
        }
        if let Some(primary) = self.authoring.nodes.graph_selected.as_ref() {
            if !self.authoring.nodes.graph_selection.contains(primary) {
                self.authoring.nodes.set_graph_selection(
                    Some(primary.clone()),
                    [primary.clone()].into_iter().collect(),
                );
            }
        } else if !self.authoring.nodes.graph_selection.is_empty() {
            self.authoring
                .nodes
                .set_graph_selection(None, Default::default());
        }
        let sync_id = egui::Id::new(("composition-graph-selection", session_id, &composition_id));
        let previous_sync = ui
            .ctx()
            .data(|data| data.get_temp::<SelectionSync>(sync_id));
        if let Some(previous) = previous_sync
            .filter(|state| state.session == session_id && state.composition == composition_id)
        {
            let timeline_layers = self.selected_ids();
            let graph_changed = previous.nodes != self.authoring.nodes.graph_selection
                || previous.primary_node != self.authoring.nodes.graph_selected;
            let timeline_changed =
                previous.layers != timeline_layers || previous.primary_layer != self.selected;
            if timeline_changed {
                let selected_nodes = g
                    .nodes
                    .iter()
                    .filter(|node| matches!(node.kind.as_str(), "source" | "layer_input"))
                    .filter(|node| {
                        node.layer
                            .as_ref()
                            .is_some_and(|layer| timeline_layers.contains(layer))
                    })
                    .map(|node| node.id.clone())
                    .collect::<std::collections::BTreeSet<_>>();
                let primary = g
                    .nodes
                    .iter()
                    .find(|node| {
                        matches!(node.kind.as_str(), "source" | "layer_input")
                            && node.layer.as_deref() == Some(self.selected.as_str())
                    })
                    .map(|node| node.id.clone())
                    .or_else(|| selected_nodes.iter().next().cloned());
                self.authoring
                    .nodes
                    .set_graph_selection(primary, selected_nodes);
            } else if graph_changed {
                let mapped = self
                    .authoring
                    .nodes
                    .graph_selection
                    .iter()
                    .filter_map(|node_id| g.nodes.iter().find(|node| &node.id == node_id))
                    .filter(|node| matches!(node.kind.as_str(), "source" | "layer_input"))
                    .filter_map(|node| node.layer.as_deref())
                    .filter(|id| doc.composition().layers.iter().any(|layer| layer.id == *id))
                    .map(str::to_owned)
                    .collect::<std::collections::BTreeSet<_>>();
                if !mapped.is_empty() {
                    let ordered = doc
                        .composition()
                        .layer_order
                        .iter()
                        .filter(|id| mapped.contains(*id))
                        .cloned()
                        .collect::<Vec<_>>();
                    let primary = self
                        .authoring
                        .nodes
                        .graph_selected
                        .as_deref()
                        .and_then(|id| g.nodes.iter().find(|node| node.id == id))
                        .filter(|node| matches!(node.kind.as_str(), "source" | "layer_input"))
                        .and_then(|node| node.layer.clone())
                        .filter(|id| mapped.contains(id))
                        .or_else(|| ordered.first().cloned());
                    if let Some(primary) = primary {
                        self.select_layer(&primary);
                        self.ux.selected = mapped;
                    }
                }
            }
        } else if self.authoring.nodes.graph_selected.is_none() {
            let selected = self.selected_ids();
            let nodes = g
                .nodes
                .iter()
                .filter(|node| matches!(node.kind.as_str(), "source" | "layer_input"))
                .filter(|node| {
                    node.layer
                        .as_ref()
                        .is_some_and(|layer| selected.contains(layer))
                })
                .map(|node| node.id.clone())
                .collect::<std::collections::BTreeSet<_>>();
            let primary = g
                .nodes
                .iter()
                .find(|node| {
                    matches!(node.kind.as_str(), "source" | "layer_input")
                        && node.layer.as_deref() == Some(self.selected.as_str())
                })
                .map(|node| node.id.clone());
            self.authoring.nodes.set_graph_selection(primary, nodes);
        }
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                sync_id,
                SelectionSync {
                    session: session_id,
                    composition: composition_id.clone(),
                    layers: self.selected_ids(),
                    primary_layer: self.selected.clone(),
                    nodes: self.authoring.nodes.graph_selection.clone(),
                    primary_node: self.authoring.nodes.graph_selected.clone(),
                },
            );
        });
        let graph_selection_before_ui = self.authoring.nodes.graph_selection.clone();
        let selected_composition_source = self
            .authoring
            .nodes
            .graph_selected
            .as_deref()
            .and_then(|id| g.nodes.iter().find(|node| node.id == id))
            .and_then(|node| node.layer.as_deref())
            .and_then(|id| doc.composition().layers.iter().find(|layer| layer.id == id))
            .and_then(|layer| layer.source.as_deref())
            .filter(|source| doc.compositions.iter().any(|comp| comp.id == *source))
            .map(str::to_owned);
        let mut open_composition = None;
        let mut return_composition = None;
        ui.horizontal_wrapped(|ui| {
            if let Some(source) = selected_composition_source.as_ref() {
                if ui.button("Open source composition").clicked() {
                    let layer = self
                        .authoring
                        .nodes
                        .graph_selected
                        .as_deref()
                        .and_then(|id| g.nodes.iter().find(|node| node.id == id))
                        .and_then(|node| node.layer.clone());
                    if let Some(layer) = layer {
                        navigation.stack.push(CompositionInputContext {
                            parent: composition_id.clone(),
                            child: source.clone(),
                            layer,
                        });
                        open_composition = Some(source.clone());
                    }
                }
            }
            if return_parent.is_some() && ui.button("Return to parent composition").clicked() {
                return_composition = return_parent.clone();
                navigation.stack.pop();
            }
        });
        if let Some(target) = open_composition.or(return_composition) {
            ui.ctx()
                .data_mut(|data| data.insert_temp(navigation_id, navigation));
            self.activate_comp(&target);
            return;
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(navigation_id, navigation.clone()));
        let drag_id = egui::Id::new(("composition-layer-list-drag", session_id, &composition_id));
        if let Some(layer)=doc.composition().layers.iter().find(|l|l.id==self.selected){
            if aetherflow_headless::mograph::source(layer).is_none(){
                self.mograph_controls(ui,&doc,layer);
            }
            if self.session.revision()!=revision{return;}
        }
        ui.label("Composition layers · timeline order");
        let mut layer_drag = ui
            .ctx()
            .data(|data| data.get_temp::<LayerListDrag>(drag_id));
        let mut drop_gap = None;
        let mut pending_order = None;
        let layer_list = ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 150.),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("composition-graph-layer-list")
                    .show(ui, |ui| {
                        for (index, id) in doc.composition().layer_order.iter().rev().enumerate() {
                            let Some(layer) = doc
                                .composition()
                                .layers
                                .iter()
                                .find(|layer| &layer.id == id)
                            else {
                                continue;
                            };
                            let row = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), 28.),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        let grip = ui
                                            .add(egui::Label::new("⠿").sense(egui::Sense::drag()));
                                        if grip.hovered() {
                                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                                        }
                                        if grip.dragged() {
                                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                        }
                                        if grip.drag_started() {
                                            layer_drag = Some(LayerListDrag {
                                                session: session_id,
                                                revision,
                                                composition: composition_id.clone(),
                                                layer: id.clone(),
                                            });
                                        }
                                        let image = graph::source_output(&doc, id).is_some();
                                        let name =
                                            ui.selectable_label(self.selected == *id, &layer.name);
                                        ui.small(if image { "Image" } else { "No image output" });
                                        if name.clicked() {
                                            self.select_layer(id);
                                        }
                                    },
                                )
                                .response;
                            let viewport = row.rect.intersect(ui.clip_rect());
                            if let Some(drag) = &layer_drag {
                                if drag.session == session_id && drag.composition == composition_id
                                {
                                    let gap = ui
                                        .input(|input| input.pointer.hover_pos())
                                        .filter(|p| viewport.contains(*p) && row.rect.contains(*p))
                                        .map(|p| {
                                            if p.y < row.rect.center().y {
                                                index
                                            } else {
                                                index + 1
                                            }
                                        });
                                    if let Some(gap) = gap {
                                        drop_gap = Some(gap);
                                        let y = if gap == index {
                                            row.rect.top()
                                        } else {
                                            row.rect.bottom()
                                        };
                                        ui.painter().line_segment(
                                            [
                                                egui::pos2(row.rect.left(), y),
                                                egui::pos2(row.rect.right(), y),
                                            ],
                                            egui::Stroke::new(1.5, Color32::WHITE),
                                        );
                                    }
                                }
                            }
                        }
                    });
            },
        );
        let _ = layer_list;
        let released = ui.input(|input| input.pointer.any_released());
        if released {
            if let (Some(drag), Some(gap)) = (layer_drag.take(), drop_gap) {
                if drag.session == session_id
                    && drag.revision == revision
                    && drag.composition == composition_id
                {
                    let old = doc.composition().layer_order.clone();
                    let new = graph::reordered_layer_order(&old, &drag.layer, gap);
                    if new != old {
                        pending_order = Some(new);
                    }
                }
            } else {
                layer_drag = None;
            }
        } else if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            layer_drag = None;
        }
        ui.ctx().data_mut(|data| {
            if let Some(drag) = layer_drag {
                data.insert_temp(drag_id, drag);
            } else {
                data.remove::<LayerListDrag>(drag_id);
            }
        });
        let mut add_item = None;
        let query_id = egui::Id::new(("composition-node-add-search", session_id, &composition_id));
        let mut query = ui
            .ctx()
            .data(|data| data.get_temp::<String>(query_id))
            .unwrap_or_default();
        let selected_layer = self.layer();
        let selected_input_available = selected_layer
            .as_ref()
            .is_some_and(|layer| graph::source_output(&doc, &layer.id).is_some());
        let unavailable_reason = if selected_layer.is_none() {
            "Select an image-producing layer in the timeline first."
        } else {
            "This layer has no supported image output (audio and camera inputs are unavailable)."
        };
        let mut source_choices: Vec<(String, String, String, bool, String)> = doc
            .assets
            .iter()
            .filter(|asset| asset.kind != "text")
            .map(|asset| {
                (
                    asset.id.clone(),
                    asset.name.clone(),
                    format!("Project Item {}", asset.kind),
                    asset.kind != "audio",
                    "Audio-only items do not produce image graph inputs.".into(),
                )
            })
            .collect();
        source_choices.extend(
            doc.compositions
                .iter()
                .filter(|composition| composition.id != composition_id)
                .map(|composition| {
                    let available = graph::preflight_composition_input_at(
                        &doc,
                        &composition_id,
                        &composition.id,
                    )
                    .is_ok();
                    (
                        composition.id.clone(),
                        composition.name.clone(),
                        "Composition Project Item".into(),
                        available,
                        "This composition would create a cycle or exceed the nesting limit.".into(),
                    )
                }),
        );
        let effect_choices = aetherflow_headless::effects::menu_catalog()
            .filter(|(kind, _, _)| *kind != "roto_brush" && *kind != "camera_tracker")
            .collect::<Vec<_>>();
        enum AddMenuAction {
            SelectedLayer,
            Effect(String, String),
            Kind(&'static str),
        }
        let mut add_action = None;
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut g.enabled, "Use connected output")
                .on_hover_text(
                    "Connected Viewer / Output drives composition preview and Render Queue",
                );
            let (popup_response, _) = egui::containers::menu::MenuButton::new("Add node")
                .config(
                    egui::containers::menu::MenuConfig::new()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                )
                .ui(ui, |ui| {
                    ui.set_min_width(280.);
                    ui.add(
                        egui::TextEdit::singleline(&mut query)
                            .id_salt(query_id)
                            .hint_text("Search nodes and categories"),
                    );
                    // Compute filtering after TextEdit has applied this frame's text input.
                    let normalized_query = query.trim().to_lowercase();
                    let matches = |label: &str, category: &str| {
                        normalized_query.is_empty()
                            || label.to_lowercase().contains(&normalized_query)
                            || category.to_lowercase().contains(&normalized_query)
                    };
                    let selected_input_visible = matches("Object Input", "Inputs");
                    let timeline_stack_visible = matches("Timeline Stack", "Inputs");
                    let project_menu_visible = matches("Project Item / Composition", "Inputs");
                    let project_choices_visible =
                        source_choices.iter().any(|(_, name, kind, _, _)| {
                            matches(name, kind) || matches(name, "Inputs")
                        });
                    let effect_matches = |label: &str, category: &str| {
                        matches(label, category) || normalized_query == "effects"
                    };
                    let effect_choices_visible = effect_choices
                        .iter()
                        .any(|(_, label, category)| effect_matches(label, category));
                    let composition_choices_visible = ["Composite", "Matte Layer", "Difference Matte", "Gradient Wipe", "Blend", "Compound Arithmetic", "Calculations", "3D Glasses", "Compound Blur", "Vector Blur", "Displacement Map", "Posterize Time", "Time Difference", "Echo", "Temporal Blend", "Timewarp"]
                        .iter()
                        .any(|label| matches(label, "Compositing"));
                    let output_visible = matches("Viewer / Output", "Outputs");
                    let any_choice_visible = selected_input_visible
                        || timeline_stack_visible
                        || project_menu_visible
                        || project_choices_visible
                        || effect_choices_visible
                        || composition_choices_visible
                        || output_visible;
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(420.)
                        .show(ui, |ui| {
                            if selected_input_visible
                                || timeline_stack_visible
                                || project_menu_visible
                                || project_choices_visible
                            {
                                ui.weak("Inputs");
                                if selected_input_visible {
                                    let response = ui.add_enabled(
                                        selected_input_available,
                                        egui::Button::new("Object Input").truncate(),
                                    );
                                    if !selected_input_available {
                                        response.on_disabled_hover_text(unavailable_reason);
                                    } else if response.clicked() {
                                        add_action = Some(AddMenuAction::SelectedLayer);
                                        ui.close();
                                    }
                                }
                                if timeline_stack_visible
                                    && ui
                                        .add_sized(
                                            [ui.available_width(), 22.],
                                            egui::Button::new("Timeline Stack").truncate(),
                                        )
                                        .on_hover_text(
                                            "Render this composition's canonical timeline stack, then process that image in the graph.",
                                        )
                                        .clicked()
                                {
                                    add_action = Some(AddMenuAction::Kind("composition_stack"));
                                    ui.close();
                                }
                                if project_menu_visible || project_choices_visible {
                                    ui.menu_button("Project Item / Composition", |ui| {
                                        if project_choices_visible {
                                            for (id, name, kind, available, reason) in
                                                &source_choices
                                            {
                                                if !(matches(name, kind) || matches(name, "Inputs"))
                                                {
                                                    continue;
                                                }
                                                let response = ui.add_enabled(
                                                    *available,
                                                    egui::Button::new(name).truncate(),
                                                );
                                                if !available {
                                                    response.on_disabled_hover_text(reason);
                                                } else if response.clicked() {
                                                    add_item = Some(id.clone());
                                                    ui.close();
                                                }
                                            }
                                        } else {
                                            ui.weak("No matching image-producing sources");
                                        }
                                    });
                                }
                            }
                            if effect_choices_visible {
                                ui.separator();
                                ui.weak("Effects");
                                for (kind, label, category) in &effect_choices {
                                    if !effect_matches(label, category) {
                                        continue;
                                    }
                                    let available = self.adjustment_package_available(kind);
                                    let response = ui.add_enabled(
                                        available,
                                        egui::Button::new(if available { (*label).to_owned() } else { format!("{label} · enable package") }).truncate().min_size(egui::vec2(ui.available_width(), 22.)),
                                    );
                                    if !available {
                                        response.on_disabled_hover_text("Enable this effect in Plugin Manager before adding it.");
                                        if ui.small_button("Open Plugin Manager…").clicked() {
                                            self.ux.plugin_manager_open = true;
                                            ui.close();
                                        }
                                    } else if response.clicked() {
                                        add_action = Some(AddMenuAction::Effect((*kind).into(), (*label).into()));
                                        ui.close();
                                    }
                                }
                            }
                            if composition_choices_visible {
                                ui.separator();
                                ui.weak("Compositing");
                                for (kind, label) in
                                    [("composite", "Composite"), ("matte", "Matte Layer"), ("difference_matte", "Difference Matte"), ("gradient_wipe", "Gradient Wipe"), ("blend_image", "Blend"), ("compound_arithmetic", "Compound Arithmetic"), ("calculations", "Calculations"), ("stereo_views", "3D Glasses"), ("compound_blur", "Compound Blur"), ("vector_blur", "Vector Blur"), ("texturize", "Texturize"), ("environment_map", "Environment Map"), ("color_link", "Color Link"), ("displacement_map", "Displacement Map"), ("posterize_time", "Posterize Time"), ("time_difference", "Time Difference"), ("echo", "Echo"), ("temporal_blend", "Temporal Blend"), ("timewarp", "Timewarp")]
                                {
                                    if matches(label, "Compositing")
                                        && ui
                                            .add_sized(
                                                [ui.available_width(), 22.],
                                                egui::Button::new(label).truncate(),
                                            )
                                            .clicked()
                                    {
                                        add_action = Some(AddMenuAction::Kind(kind));
                                        ui.close();
                                    }
                                }
                            }
                            if output_visible {
                                ui.separator();
                                ui.weak("Outputs");
                                let has_output = g.nodes.iter().any(|node| node.kind == "output");
                                let response = ui.add_enabled(
                                    !has_output,
                                    egui::Button::new("Viewer / Output").truncate(),
                                );
                                if has_output {
                                    response.on_disabled_hover_text(
                                        "A composition graph has one Viewer / Output.",
                                    );
                                } else if response.clicked() {
                                    add_action = Some(AddMenuAction::Kind("output"));
                                    ui.close();
                                }
                            }
                            if !any_choice_visible {
                                ui.weak("No matching node");
                            }
                        });
                });
            if popup_response.clicked() {
                // Search is scoped to one open popup; reopening always starts clean.
                query.clear();
            }
            if let Some(action) = add_action.take() {
                match action {
                    AddMenuAction::SelectedLayer => {
                        if let Some(layer) = selected_layer.as_ref() {
                            let mut node = graph::new_node(&g, "source");
                            node.layer = Some(layer.id.clone());
                            node.name = layer.name.clone();
                            g.nodes.push(node);
                        }
                    }
                    AddMenuAction::Effect(kind, label) => {
                        if self.adjustment_package_available(&kind) {
                            let mut node = graph::new_node(&g, "effect");
                            node.name = label;
                            node.effect = Some(aetherflow_headless::effects::new_effect(&kind));
                            g.nodes.push(node);
                        } else {
                            self.ux.plugin_manager_open = true;
                            self.status = format!("Enable {kind} in Plugin Manager before adding it.");
                        }
                    }
                    AddMenuAction::Kind(kind) => g.nodes.push(graph::new_node(&g, kind)),
                }
            }
            if ui
                .add_enabled(
                    !self.authoring.nodes.graph_selection.is_empty(),
                    egui::Button::new("Delete selected nodes"),
                )
                .clicked()
            {
                let removed = self.authoring.nodes.graph_selection.clone();
                g.nodes.retain(|node| !removed.contains(&node.id));
                for n in &mut g.nodes {
                    if n.source.as_ref().is_some_and(|id| removed.contains(id)) {
                        n.source = None;
                    }
                    if n.secondary.as_ref().is_some_and(|id| removed.contains(id)) {
                        n.secondary = None;
                    }
                    n.layer_inputs.retain(|binding| !removed.contains(&binding.node_id));
                }
                self.authoring.nodes.set_graph_selection(None, Default::default());
                g.enabled = false;
            }
        });
        ui.ctx().data_mut(|data| data.insert_temp(query_id, query));
        if let Some(source) = add_item {
            match graph::preflight_composition_input(&doc, &source)
                .and_then(|()| editor::centered_instance(&doc, &source))
            {
                Ok((id, Command::ReplaceDocument { document })) => {
                    doc = document;
                    let mut n = graph::new_node(&g, "source");
                    n.name = doc
                        .composition()
                        .layers
                        .iter()
                        .find(|l| l.id == id)
                        .unwrap()
                        .name
                        .clone();
                    n.layer = Some(id);
                    g.nodes.push(n);
                }
                Err(e) => self.status = e.to_string(),
                _ => (),
            }
        }
        ui.small("Object Inputs reference canonical timeline layers. Viewer / Output follows explicit graph connections when enabled; timeline reordering does not rewrite a custom graph.");
        let mut replace_input = None;
        let mut input_mode_edit = None;
        let mut stack_binding_edit = None;
        let mut disconnected_missing_binding = false;
        let contribution_candidates: Vec<_> = g
            .nodes
            .iter()
            .filter_map(|candidate| {
                let layer = graph::contribution_layer_for_node(&g, &candidate.id)?;
                Some((candidate.id.clone(), candidate.name.clone(), layer))
            })
            .collect();
        let processable_inputs: std::collections::BTreeSet<_> = g
            .nodes
            .iter()
            .filter(|node| {
                node.kind == "source"
                    && node.layer.as_deref().is_some_and(|layer| {
                        graph::contribution_unavailable_reason(&doc, layer).is_none()
                    })
                    && graph::can_become_layer_input(&g, &node.id)
            })
            .map(|node| node.id.clone())
            .collect();
        // The selected node is mutably borrowed below while its controls are
        // drawn. Keep the read-only graph snapshot used by effect-input
        // histograms outside that borrow.
        let graph_input_snapshot = g.clone();
        if !scoped||inspector.is_some(){
        let ui=inspector.as_deref_mut().unwrap_or(ui);
        if let Some(selected) = &self.authoring.nodes.graph_selected {
            if let Some(n) = g.nodes.iter_mut().find(|n| &n.id == selected) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(if n.kind == "source" || n.kind == "layer_input" {
                        "Object Input"
                    } else {
                        n.name.as_str()
                    });
                    if n.kind == "source" || n.kind == "layer_input" {
                        let processing_input = n.kind == "layer_input";
                        let previous_layer = n.layer.clone();
                        if n.kind == "source" {
                        ui.menu_button("Project input", |ui| {
                            for (id, name) in doc
                                .assets
                                .iter()
                                .filter(|a| a.kind != "text")
                                .map(|a| (&a.id, &a.name))
                                .chain(
                                    doc.compositions
                                        .iter()
                                        .filter(|c| c.id != doc.composition().id)
                                        .map(|c| (&c.id, &c.name)),
                                )
                            {
                                if ui.button(name).clicked() {
                                    replace_input = Some((n.id.clone(), id.clone()));
                                    ui.close();
                                }
                            }
                        });
                        }
                        egui::ComboBox::from_id_salt("source-layer")
                            .selected_text(
                                doc.composition()
                                    .layers
                                    .iter()
                                    .find(|l| Some(&l.id) == n.layer.as_ref())
                                    .map_or("Missing layer · choose an Object Input", |l| {
                                        l.name.as_str()
                                    }),
                            )
                            .show_ui(ui, |ui| {
                                for id in &doc.composition().layer_order {
                                    let Some(l) =
                                        doc.composition().layers.iter().find(|l| &l.id == id)
                                    else {
                                        continue;
                                    };
                                    let available = if processing_input {
                                        graph::contribution_unavailable_reason(&doc, &l.id).is_none()
                                    } else {
                                        graph::source_output(&doc, &l.id).is_some()
                                    };
                                    if available {
                                        ui.selectable_value(
                                            &mut n.layer,
                                            Some(l.id.clone()),
                                            &l.name,
                                        );
                                    }
                                }
                            });
                        if n.layer != previous_layer {
                            input_mode_edit = Some((n.id.clone(), None, n.layer.clone()));
                        }
                        let binding = n.layer.as_deref();
                        let status = if processing_input {
                            binding
                                .and_then(|id| graph::contribution_unavailable_reason(&doc, id))
                                .map_or("Processed layer contribution", |reason| reason)
                        } else if binding.is_none_or(|id| !graph::source_layer_exists(&doc, id)) {
                            "Missing layer · choose a timeline layer"
                        } else if binding.and_then(|id| graph::source_output(&doc, id)).is_some() {
                            "Image"
                        } else {
                            "No image output · audio and camera inputs are not supported here"
                        };
                        ui.small(format!("Available output: {status}"));
                        let can_process = processable_inputs.contains(&n.id);
                        let mut process_layer = processing_input;
                        let response = ui.add_enabled(
                            can_process || processing_input,
                            egui::Checkbox::new(&mut process_layer, "Process this layer in graph"),
                        );
                        if response.changed() {
                            input_mode_edit = Some((n.id.clone(), Some(process_layer), n.layer.clone()));
                        }
                        if !can_process && !processing_input {
                            response.on_disabled_hover_text(
                                "Choose a supported image layer without graph inputs to enable per-layer processing.",
                            );
                        }
                    }
                    if n.kind == "composition_stack" {
                        ui.small("Uses the canonical composition layer list above. Reordering there changes this source immediately; no layer state is copied into the graph.");
                        ui.separator();
                        ui.label("Processed layer inputs");
                        ui.small("Choose a connected Object Input effect branch for a timeline layer. Unbound rows render normally.");
                        egui::ScrollArea::vertical()
                            .id_salt(("timeline-stack-inputs", session_id, &composition_id, &n.id))
                            .max_height(180.)
                            .show(ui, |ui| {
                                for layer_id in &doc.composition().layer_order {
                                    let Some(layer) = doc.composition().layers.iter().find(|layer| &layer.id == layer_id) else {
                                        continue;
                                    };
                                    let reason = graph::contribution_unavailable_reason(&doc, layer_id);
                                    let existing = n.layer_inputs.iter().find(|binding| binding.layer_id == *layer_id).map(|binding| binding.node_id.clone());
                                    let existing_name = existing
                                        .as_deref()
                                        .and_then(|id| contribution_candidates.iter().find(|(candidate_id, _, _)| candidate_id == id))
                                        .map(|(_, name, _)| name.as_str())
                                        .unwrap_or(if existing.is_some() { "Missing input" } else { "Canonical layer" });
                                    let mut choice = existing.clone();
                                    ui.horizontal(|ui| {
                                        ui.add(egui::Label::new(&layer.name).truncate());
                                        let combo = egui::ComboBox::from_id_salt(("timeline-stack-layer-input", &n.id, layer_id))
                                            .selected_text(existing_name);
                                        combo.show_ui(ui, |ui| {
                                            ui.selectable_value(&mut choice, None, "Canonical layer");
                                            if reason.is_none() || existing.is_some() {
                                                for (node_id, node_name, source_layer) in &contribution_candidates {
                                                    if source_layer != layer_id { continue; }
                                                    let mut label = node_name.clone();
                                                    if existing.as_deref() == Some(node_id) {
                                                        label.push_str(" · connected");
                                                    }
                                                    ui.selectable_value(&mut choice, Some(node_id.clone()), label);
                                                }
                                            }
                                        });
                                        if choice != existing {
                                            stack_binding_edit = Some((n.id.clone(), layer_id.clone(), choice.clone()));
                                        }
                                    });
                                    if existing.is_none() {
                                        if let Some(reason) = reason {
                                            ui.small(format!("Not available: {reason}"));
                                        }
                                    }
                                }
                            });
                        for binding in n.layer_inputs.iter().filter(|binding| {
                            !doc.composition()
                                .layer_order
                                .iter()
                                .any(|layer| layer == &binding.layer_id)
                        }) {
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(
                                    Color32::LIGHT_RED,
                                    format!(
                                        "Missing timeline layer · {}",
                                        binding.layer_id
                                    ),
                                );
                                if ui.small_button("Disconnect").clicked() {
                                    disconnected_missing_binding = true;
                                    stack_binding_edit = Some((
                                        n.id.clone(),
                                        binding.layer_id.clone(),
                                        None,
                                    ));
                                }
                            });
                        }
                    }
                    if ["composite", "matte"].contains(&n.kind.as_str()) {
                        egui::ComboBox::from_id_salt("node-mode")
                            .selected_text(&n.mode)
                            .show_ui(ui, |ui| {
                                let modes = if n.kind == "composite" {
                                    aetherflow_headless::document::BLEND_MODES.as_slice()
                                } else {
                                    aetherflow_headless::document::MATTE_MODES.as_slice()
                                };
                                for m in modes {
                                    ui.selectable_value(&mut n.mode, (*m).into(), *m);
                                }
                            });
                    }
                    if let Some(settings) = &mut n.timewarp {
                        icons::property_row(ui, "Method", |ui| {
                            egui::ComboBox::from_id_salt("timewarp-method")
                                .selected_text(if settings.frame_mix { "Frame Mix" } else { "Whole Frames" })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut settings.frame_mix, false, "Whole Frames");
                                    ui.selectable_value(&mut settings.frame_mix, true, "Frame Mix");
                                });
                        });
                        icons::property_row(ui, "Adjust Time By", |ui| {
                            egui::ComboBox::from_id_salt("timewarp-input")
                                .selected_text(if settings.use_source_frame { "Source Frame" } else { "Speed" })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut settings.use_source_frame, false, "Speed");
                                    ui.selectable_value(&mut settings.use_source_frame, true, "Source Frame");
                                });
                        });
                        if settings.use_source_frame {
                            icons::property_row(ui, "Source Frame", |ui| {
                                ui.add(icons::Number::new(&mut settings.source_frame).range(-100000..=100000));
                            });
                        } else {
                            icons::property_row(ui, "Speed", |ui| {
                                ui.add(icons::Number::new(&mut settings.speed).range(0..=1000).suffix("%"));
                            });
                        }
                    }
                    if let Some(settings) = &mut n.temporal_blend {
                        icons::property_row(ui, "Backward Steps", |ui| {
                            ui.add(icons::Number::new(&mut settings.backward).range(0..=8));
                        });
                        icons::property_row(ui, "Forward Steps", |ui| {
                            ui.add(icons::Number::new(&mut settings.forward).range(0..=8));
                        });
                    }
                    if let Some(settings) = &mut n.echo {
                        icons::property_row(ui, "Frame Offset", |ui| {
                            ui.add(icons::Number::new(&mut settings.offset_frames).range(-720..=720));
                        });
                        icons::property_row(ui, "Number of Echoes", |ui| {
                            ui.add(icons::Number::new(&mut settings.echoes).range(0..=8));
                        });
                        icons::property_row(ui, "Starting Intensity", |ui| {
                            ui.add(icons::Number::new(&mut settings.intensity).range(0.0..=1.0));
                        });
                        icons::property_row(ui, "Decay", |ui| {
                            ui.add(icons::Number::new(&mut settings.decay).range(0.0..=1.0));
                        });
                        icons::property_row(ui, "Operator", |ui| {
                            egui::ComboBox::from_id_salt("echo-operator")
                                .selected_text(graph::ECHO_OPERATORS[usize::from(settings.operator)])
                                .show_ui(ui, |ui| {
                                    for (index,label) in graph::ECHO_OPERATORS.iter().enumerate() {
                                        ui.selectable_value(&mut settings.operator,index as u8,*label);
                                    }
                                });
                        });
                    }
                    if let Some(settings) = &mut n.time_difference {
                        icons::property_row(ui, "Frame Offset", |ui| {
                            ui.add(icons::Number::new(&mut settings.offset_frames).range(-720..=720));
                        });
                        icons::property_row(ui, "Contrast", |ui| {
                            ui.add(icons::Number::new(&mut settings.contrast).range(0.0..=100.0).suffix("%"));
                        });
                        icons::property_row(ui, "Absolute Difference", |ui| {
                            ui.checkbox(&mut settings.absolute, "");
                        });
                        icons::property_row(ui, "Alpha Channel", |ui| {
                            egui::ComboBox::from_id_salt("time-difference-alpha")
                                .selected_text(graph::TIME_DIFFERENCE_ALPHA[usize::from(settings.alpha)])
                                .show_ui(ui, |ui| {
                                    for (index,label) in graph::TIME_DIFFERENCE_ALPHA.iter().enumerate() {
                                        ui.selectable_value(&mut settings.alpha,index as u8,*label);
                                    }
                                });
                        });
                    }
                    if let Some(settings) = &mut n.posterize_time {
                        icons::property_row(ui, "Frame Rate", |ui| {
                            ui.add(icons::Number::new(&mut settings.frame_rate).range(0.1..=99.0).suffix(" fps"));
                        });
                    }
                    if let Some(settings) = &mut n.displacement_map {
                        for (axis, label, channel, maximum) in [
                            ("x", "Horizontal", &mut settings.x_channel, &mut settings.max_x),
                            ("y", "Vertical", &mut settings.y_channel, &mut settings.max_y),
                        ] {
                            icons::property_row(ui, label, |ui| {
                                egui::ComboBox::from_id_salt(("displacement-channel", axis))
                                    .selected_text(graph::DISPLACEMENT_CHANNELS[usize::from(*channel)])
                                    .show_ui(ui, |ui| {
                                        for (index, name) in graph::DISPLACEMENT_CHANNELS.iter().enumerate() {
                                            ui.selectable_value(channel, index as u8, *name);
                                        }
                                    });
                            });
                            let label = if axis == "x" { "Max Horizontal" } else { "Max Vertical" };
                            icons::property_row(ui, label, |ui| {
                                ui.add(icons::Number::new(maximum).range(-32_000.0..=32_000.0).suffix(" px"));
                            });
                        }
                        icons::property_row(ui, "Wrap Pixels Around", |ui| {
                            ui.checkbox(&mut settings.wrap, "");
                        });
                    }
                    if let Some(settings) = &mut n.color_link {
                        icons::property_row(ui, "Blending Mode", |ui| {
                            let choices = ["Normal", "Multiply", "Screen"];
                            egui::ComboBox::from_id_salt("color-link-blend")
                                .selected_text(choices[usize::from(settings.blend)])
                                .show_ui(ui, |ui| {
                                    for (index, name) in choices.iter().enumerate() {
                                        ui.selectable_value(&mut settings.blend, index as u8, *name);
                                    }
                                });
                        });
                        icons::property_row(ui, "Opacity", |ui| {
                            ui.add(icons::Number::new(&mut settings.opacity).range(0.0..=100.0).suffix("%"));
                        });
                    }
                    if let Some(settings) = &mut n.environment_map {
                        icons::property_row(ui, "Mapping", |ui| {
                            let choices = ["Spherical", "Probe", "Vertical Cross"];
                            egui::ComboBox::from_id_salt("environment-mapping")
                                .selected_text(choices[usize::from(settings.mapping)])
                                .show_ui(ui, |ui| {
                                    for (index, name) in choices.iter().enumerate() {
                                        ui.selectable_value(&mut settings.mapping, index as u8, *name);
                                    }
                                });
                        });
                        icons::property_row(ui, "Horizontal Pan", |ui| {
                            ui.add(icons::Number::new(&mut settings.pan).range(-360.0..=360.0).suffix("°"));
                        });
                        icons::property_row(ui, "Height", |ui| {
                            ui.add(icons::Number::new(&mut settings.height).range(0.0..=100.0).suffix("%"));
                        });
                        icons::property_row(ui, "Filter Environment", |ui| {
                            ui.checkbox(&mut settings.filter, "");
                        });
                    }
                    if let Some(settings) = &mut n.texturize {
                        icons::property_row(ui, "Light Direction", |ui| {
                            ui.add(icons::Number::new(&mut settings.direction).range(-360.0..=360.0).suffix("°"));
                        });
                        icons::property_row(ui, "Texture Contrast", |ui| {
                            ui.add(icons::Number::new(&mut settings.contrast).range(0.0..=2.0));
                        });
                    }
                    if let Some(settings) = &mut n.vector_blur {
                        for (label, value, options) in [
                            ("Type", &mut settings.mode, graph::VECTOR_BLUR_MODES.as_slice()),
                            ("Property", &mut settings.channel, graph::VECTOR_BLUR_CHANNELS.as_slice()),
                        ] {
                            icons::property_row(ui, label, |ui| {
                                egui::ComboBox::from_id_salt(("vector-blur",label))
                                    .selected_text(options[usize::from(*value)])
                                    .show_ui(ui, |ui| {
                                        for (index,name) in options.iter().enumerate() {
                                            ui.selectable_value(value,index as u8,*name);
                                        }
                                    });
                            });
                        }
                        icons::property_row(ui, "Amount", |ui| { ui.add(icons::Number::new(&mut settings.amount).range(0.0..=128.0).suffix(" px")); });
                        icons::property_row(ui, "Angle Offset", |ui| { ui.add(icons::Number::new(&mut settings.angle).range(-360.0..=360.0).suffix("°")); });
                        icons::property_row(ui, "Map Softness", |ui| { ui.add(icons::Number::new(&mut settings.softness).range(0..=7).suffix(" px")); });
                    }
                    if let Some(settings) = &mut n.compound_blur {
                        icons::property_row(ui, "Maximum Blur", |ui| {
                            ui.add(icons::Number::new(&mut settings.radius).range(0.0..=128.0).suffix(" px"));
                        });
                        icons::property_row(ui, "Invert Blur", |ui| { ui.checkbox(&mut settings.invert, ""); });
                    }
                    if let Some(settings) = &mut n.stereo_views {
                        icons::property_row(ui, "3D View", |ui| {
                            egui::ComboBox::from_id_salt("stereo-views")
                                .selected_text(graph::STEREO_VIEWS[usize::from(settings.view)])
                                .show_ui(ui, |ui| {
                                    for (index, name) in graph::STEREO_VIEWS.iter().enumerate() {
                                        ui.selectable_value(&mut settings.view, index as u8, *name);
                                    }
                                });
                        });
                        icons::property_row(ui, "Swap Left–Right", |ui| { ui.checkbox(&mut settings.swap, ""); });
                        for (label, value) in [("Convergence", &mut settings.convergence), ("Vertical Alignment", &mut settings.vertical)] {
                            icons::property_row(ui, label, |ui| {
                                ui.add(icons::Number::new(value).range(-1000.0..=1000.0).suffix(" px"));
                            });
                        }
                    }
                    if let Some(settings) = &mut n.calculations {
                        for (label, value, options) in [
                            ("Input Channel", &mut settings.input_channel, graph::CALCULATIONS_CHANNELS.as_slice()),
                            ("Second Image Channel", &mut settings.secondary_channel, graph::CALCULATIONS_CHANNELS.as_slice()),
                            ("Blending Mode", &mut settings.blend, graph::CALCULATIONS_BLEND_MODES.as_slice()),
                        ] {
                            icons::property_row(ui, label, |ui| {
                                egui::ComboBox::from_id_salt(("calculations", label))
                                    .selected_text(options[usize::from(*value)])
                                    .show_ui(ui, |ui| {
                                        for (index, name) in options.iter().enumerate() {
                                            ui.selectable_value(value, index as u8, *name);
                                        }
                                    });
                            });
                        }
                        for (label, value) in [
                            ("Invert Input", &mut settings.invert_input),
                            ("Invert Second Image", &mut settings.invert_secondary),
                            ("Preserve Transparency", &mut settings.preserve_transparency),
                        ] {
                            icons::property_row(ui, label, |ui| { ui.checkbox(value, ""); });
                        }
                        icons::property_row(ui, "Second Image Opacity", |ui| {
                            ui.add(icons::Number::new(&mut settings.secondary_opacity).range(0.0..=100.0).suffix("%"));
                        });
                    }
                    if let Some(settings) = &mut n.compound_arithmetic {
                        for (label, value, options) in [
                            ("Operator", &mut settings.operator, graph::COMPOUND_ARITHMETIC_OPERATORS.as_slice()),
                            ("Channels", &mut settings.channels, graph::COMPOUND_ARITHMETIC_CHANNELS.as_slice()),
                            ("Overflow", &mut settings.overflow, graph::COMPOUND_ARITHMETIC_OVERFLOW.as_slice()),
                        ] {
                            icons::property_row(ui, label, |ui| {
                                egui::ComboBox::from_id_salt(("compound-arithmetic", label))
                                    .selected_text(options[usize::from(*value)])
                                    .show_ui(ui, |ui| {
                                        for (index, name) in options.iter().enumerate() {
                                            ui.selectable_value(value, index as u8, *name);
                                        }
                                    });
                            });
                        }
                        icons::property_row(ui, "Blend With Original", |ui| {
                            ui.add(icons::Number::new(&mut settings.original).range(0.0..=100.0).suffix("%"));
                        });
                    }
                    if let Some(settings) = &mut n.blend_image {
                        icons::property_row(ui, "Mode", |ui| {
                            egui::ComboBox::from_id_salt("blend-image-mode")
                                .selected_text(graph::BLEND_IMAGE_MODES[usize::from(settings.mode)])
                                .show_ui(ui, |ui| {
                                    for (index, label) in graph::BLEND_IMAGE_MODES.iter().enumerate() {
                                        ui.selectable_value(&mut settings.mode, index as u8, *label);
                                    }
                                });
                        });
                        icons::property_row(ui, "Blend With Original", |ui| {
                            ui.add(icons::Number::new(&mut settings.original).range(0.0..=100.0).suffix("%"));
                        });
                    }
                    if let Some(settings) = &mut n.gradient_wipe {
                        icons::property_row(ui, "Transition Completion", |ui| {
                            ui.add(icons::Number::new(&mut settings.completion).range(0.0..=100.0).suffix("%"));
                        });
                        icons::property_row(ui, "Transition Softness", |ui| {
                            ui.add(icons::Number::new(&mut settings.softness).range(0.0..=100.0).suffix("%"));
                        });
                        icons::property_row(ui, "Invert Gradient", |ui| {
                            ui.checkbox(&mut settings.invert, "");
                        });
                    }
                    if let Some(settings) = &mut n.difference_matte {
                        use graph::DifferenceMatteView;
                        icons::property_row(ui, "View", |ui| {
                            let selected = match settings.view {
                                DifferenceMatteView::Final => "Final Output",
                                DifferenceMatteView::Source => "Source Only",
                                DifferenceMatteView::Matte => "Matte Only",
                            };
                            egui::ComboBox::from_id_salt("difference-matte-view")
                                .selected_text(selected)
                                .show_ui(ui, |ui| {
                                    for (view, label) in [
                                        (DifferenceMatteView::Final, "Final Output"),
                                        (DifferenceMatteView::Source, "Source Only"),
                                        (DifferenceMatteView::Matte, "Matte Only"),
                                    ] {
                                        ui.selectable_value(&mut settings.view, view, label);
                                    }
                                });
                        });
                        icons::property_row(ui, "Matching Tolerance", |ui| {
                            ui.add(icons::Number::new(&mut settings.tolerance).range(0.0..=100.0).suffix("%"));
                        });
                        icons::property_row(ui, "Matching Softness", |ui| {
                            ui.add(icons::Number::new(&mut settings.softness).range(0.0..=100.0).suffix("%"));
                        });
                    }
                    if let Some(e) = &mut n.effect {
                        let identity = ui.id().with((
                            "curves-editor",
                            self.session.snapshot().session_id,
                            doc.composition().id.clone(),
                            n.id.clone(),
                            self.session.revision(),
                        ));
                        match aetherflow_headless::workflows::timeline_effect_owner(
                            &doc,
                            &doc.composition().id,
                            &n.id,
                        ) {
                            Ok(Some(_owner)) => {
                                if icons::visibility(ui, e.enabled).clicked() {
                                    e.enabled = !e.enabled;
                                }
                                let mut changed = false;
                                let mut no_lane = None;
                                let session_id = self.session.snapshot().session_id;
                                let revision = self.session.revision();
                                ui.allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), 0.),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        workspace::effect_parameters_with_context(
                                            ui,
                                            e,
                                            &mut changed,
                                            identity,
                                            Some(self.time()),
                                            None,
                                            None,
                                            &mut no_lane,
                                            Some(super::color_adjustments_ui::InputSource::CompositionGraph {
                                                document: &doc,
                                                graph: &graph_input_snapshot,
                                                node_id: &n.id,
                                            }),
                                            session_id,
                                            revision,
                                            aetherflow_headless::precision::depth(&doc),
                                            &mut self.color_adjustments,
                                        );
                                    },
                                );
                            }
                            Ok(None) => {
                                if icons::visibility(ui, e.enabled).clicked() {
                                    e.enabled = !e.enabled;
                                }
                                let mut changed = false;
                                let mut no_lane = None;
                                let session_id = self.session.snapshot().session_id;
                                let revision = self.session.revision();
                                ui.allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), 0.),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        workspace::effect_parameters_with_context(
                                            ui,
                                            e,
                                            &mut changed,
                                            identity,
                                            Some(self.time()),
                                            None,
                                            None,
                                            &mut no_lane,
                                            Some(super::color_adjustments_ui::InputSource::CompositionGraph {
                                                document: &doc,
                                                graph: &graph_input_snapshot,
                                                node_id: &n.id,
                                            }),
                                            session_id,
                                            revision,
                                            aetherflow_headless::precision::depth(&doc),
                                            &mut self.color_adjustments,
                                        );
                                    },
                                );
                            }
                            Err(error) => {
                                ui.small(format!("Workflow effect unavailable: {error}"));
                            }
                        }
                    }
                });
            }
        }
        }
        if let Some((node_id, processing_mode, layer)) = input_mode_edit {
            let disconnect_contribution = processing_mode == Some(false);
            if let Some(node) = g.nodes.iter_mut().find(|node| node.id == node_id) {
                if let Some(processing_mode) = processing_mode {
                    node.kind = if processing_mode {
                        "layer_input"
                    } else {
                        "source"
                    }
                    .into();
                }
                node.layer = layer;
            }
            if disconnect_contribution {
                for stack in g
                    .nodes
                    .iter_mut()
                    .filter(|candidate| candidate.kind == "composition_stack")
                {
                    stack
                        .layer_inputs
                        .retain(|binding| binding.node_id != node_id);
                }
            }
        }
        if let Some((stack_id, layer_id, input_id)) = stack_binding_edit {
            if let Some(stack) = g
                .nodes
                .iter_mut()
                .find(|node| node.id == stack_id && node.kind == "composition_stack")
            {
                stack
                    .layer_inputs
                    .retain(|binding| binding.layer_id != layer_id);
                if let Some(node_id) = input_id {
                    stack
                        .layer_inputs
                        .push(graph::LayerInputBinding { layer_id, node_id });
                }
            }
        }
        if let Some((node, source)) = replace_input {
            match graph::preflight_composition_input(&doc, &source)
                .and_then(|()| editor::centered_instance(&doc, &source))
            {
                Ok((id, Command::ReplaceDocument { document })) => {
                    doc = document;
                    if let Some(n) = g.nodes.iter_mut().find(|n| n.id == node) {
                        n.name = doc
                            .composition()
                            .layers
                            .iter()
                            .find(|l| l.id == id)
                            .unwrap()
                            .name
                            .clone();
                        n.layer = Some(id);
                    }
                }
                Err(e) => self.status = e.to_string(),
                _ => (),
            }
        }
        let mut source_layer_edit = None;
        if !scoped||inspector.is_some(){
        let ui=inspector.as_deref_mut().unwrap_or(ui);
        if let Some(selected) = self.authoring.nodes.graph_selected.as_deref() {
            let source_binding = g
                .nodes
                .iter()
                .find(|node| node.id == selected && node.kind == "source")
                .and_then(|node| {
                    node.layer
                        .as_deref()
                        .map(|layer| (node.id.clone(), layer.to_owned()))
                })
                .and_then(|(node, layer)| {
                    doc.composition()
                        .layers
                        .iter()
                        .find(|candidate| candidate.id == layer)
                        .and_then(|instance| instance.source.as_deref())
                        .filter(|source| {
                            doc.compositions
                                .iter()
                                .any(|composition| composition.id == *source)
                        })
                        .map(|source| (node, layer, source.to_owned()))
                });
            if let Some((node, instance_layer, source_composition)) = source_binding {
                source_layer_edit = self.source_composition_layers(
                    ui,
                    &doc,
                    SourceCompositionBinding {
                        session: session_id,
                        revision,
                        parent: &composition_id,
                        node: &node,
                        instance_layer: &instance_layer,
                        source_composition: &source_composition,
                    },
                );
            }
        }
        }
        let position_map: std::collections::BTreeMap<_, _> = g
            .nodes
            .iter()
            .map(|node| {
                let key = format!("graph:{}:{}", composition_id, node.id);
                let position = self
                    .ux
                    .prefs
                    .node_positions
                    .get(&key)
                    .copied()
                    .unwrap_or(node.position);
                (node.id.clone(), position)
            })
            .collect();
        let layer_port_count = doc.composition().layer_order.len();
        let all_bounds = graph_bounds(&g, &position_map, layer_port_count);
        let mut frame_target = self.authoring.nodes.workflows.composition_reveal_requested.take();
        let mut fit_graph = std::mem::take(&mut self.authoring.nodes.workflows.composition_fit_requested);
        let view_id = egui::Id::new(("composition-graph-scene", session_id, &composition_id));
        let current_zoom = ui.ctx().data(|data| {
            data.get_temp::<GraphSceneView>(view_id)
                .map(|view| view.to_global.scaling)
                .unwrap_or(1.)
        });
        let mut min_zoom = ui.ctx().data(|data| {
            data.get_temp::<GraphSceneView>(view_id)
                .map(|view| view.min_zoom)
                .unwrap_or(0.1)
        });
        let find_query_id = egui::Id::new(("composition-graph-find", session_id, &composition_id));
        let mut find_query = ui
            .ctx()
            .data(|data| data.get_temp::<String>(find_query_id))
            .unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            let (find_response, _) = egui::containers::menu::MenuButton::new("Find node")
                .config(
                    egui::containers::menu::MenuConfig::new()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                )
                .ui(ui, |ui| {
                    ui.set_min_width(250.);
                    ui.add(
                        egui::TextEdit::singleline(&mut find_query)
                            .id_salt(find_query_id)
                            .hint_text("Search graph nodes"),
                    );
                    let query = find_query.trim().to_lowercase();
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(300.)
                        .show(ui, |ui| {
                            let mut found = false;
                            for node in &g.nodes {
                                let label = graph_node_label(node);
                                if !query.is_empty()
                                    && !node.name.to_lowercase().contains(&query)
                                    && !label.to_lowercase().contains(&query)
                                    && !node.id.to_lowercase().contains(&query)
                                {
                                    continue;
                                }
                                found = true;
                                let text = format!("{} · {}", node.name, label);
                                if ui.add(egui::Button::new(text).truncate()).clicked() {
                                    self.authoring
                                        .nodes
                                        .select_graph_node(&node.id, egui::Modifiers::default());
                                    frame_target = Some(node.id.clone());
                                    ui.close();
                                }
                            }
                            if !found {
                                ui.weak("No matching graph node");
                            }
                        });
                });
            if find_response.clicked() {
                find_query.clear();
            }
            ui.ctx()
                .data_mut(|data| data.insert_temp(find_query_id, find_query.clone()));
            if !scoped{
                let r=ui.add_enabled_ui(!g.nodes.is_empty(),|ui|icons::button(ui,icons::Icon::Fit,false,"Frame All · fit every graph node")).inner;
                #[cfg(test)] ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("composition-native-frame-all-test"),r.rect));
                if r.clicked(){fit_graph=true;}
            }
            let selected_exists = self
                .authoring
                .nodes
                .graph_selected
                .as_ref()
                .is_some_and(|selected| g.nodes.iter().any(|node| &node.id == selected));
            if ui
                .add_enabled(selected_exists, egui::Button::new("Frame selected"))
                .on_hover_text("Center and fit the selected node")
                .clicked()
            {
                frame_target = self.authoring.nodes.graph_selected.clone();
            }
            ui.weak(format!("{:.0}%", current_zoom * 100.));
        });
        let initial_view = all_bounds.map_or_else(
            || {
                Rect::from_min_size(
                    egui::Pos2::ZERO,
                    ui.available_size_before_wrap().max(egui::vec2(1., 1.)),
                )
            },
            |bounds| bounds.expand(100.),
        );
        let mut scene_rect = ui
            .ctx()
            .data(|data| {
                data.get_temp::<GraphSceneView>(view_id)
                    .map(|view| view.rect)
            })
            .unwrap_or(initial_view);
        if fit_graph {
            if let Some(bounds) = all_bounds {
                scene_rect = bounds.expand(100.);
            }
        }
        if let Some(target) = frame_target.as_ref() {
            if let (Some(position), Some(node)) = (
                position_map.get(target),
                g.nodes.iter().find(|node| &node.id == target),
            ) {
                scene_rect = graph_node_rect_for(*position, node, layer_port_count).expand(90.);
            }
        }
        let mut connect = None;
        let mut connect_layer = None;
        let mut graph_layout_commit = None;
        let mut scene_transform = egui::emath::TSTransform::IDENTITY;
        let available = ui.available_size_before_wrap();
        let viewport_size = egui::vec2(available.x, available.y.clamp(100., 480.));
        let scene_extent = all_bounds.map_or(egui::vec2(1200., 800.), |bounds| {
            (bounds.max.to_vec2() + egui::vec2(200., 200.)).max(egui::vec2(1200., 800.))
        });
        let scene_viewport = Rect::from_min_size(ui.cursor().min, viewport_size);
        let fit_zoom = all_bounds.map_or(0.1, |bounds| {
            let padded = bounds.expand(100.);
            (viewport_size.x / padded.width()).min(viewport_size.y / padded.height()) * 0.95
        });
        if fit_graph {
            min_zoom = fit_zoom.clamp(0.001, 0.1);
        }
        ui.small("Scroll to pan · pinch or Control+wheel to zoom · middle-drag to pan");
        ui.allocate_ui_with_layout(
            viewport_size,
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                let mut header_pan_delta = Vec2::ZERO;
                egui::Scene::new()
                    .zoom_range(min_zoom..=2.0)
                    .max_inner_size(scene_extent)
                    .drag_pan_buttons(egui::DragPanButtons::MIDDLE)
                    .show(ui, &mut scene_rect, |ui| {
                        scene_transform = ui
                            .ctx()
                            .layer_transform_to_global(ui.layer_id())
                            .unwrap_or(egui::emath::TSTransform::IDENTITY);
                        let origin = ui.cursor().min;
                        let mut rects = std::collections::BTreeMap::new();
                        for n in &g.nodes {
                            let pos = position_map[&n.id];
                            rects.insert(
                                n.id.clone(),
                                graph_node_rect_for(pos, n, layer_port_count)
                                    .translate(origin.to_vec2()),
                            );
                        }
                        for n in &g.nodes {
                            let r = rects[&n.id];
                            for (input, offset) in [(&n.source, 45.), (&n.secondary, 68.)] {
                                if let Some(source) = input.as_ref().and_then(|id| rects.get(id)) {
                                    ui.painter().line_segment(
                                        [
                                            egui::pos2(source.right(), source.top() + 45.),
                                            egui::pos2(r.left(), r.top() + offset),
                                        ],
                                        egui::Stroke::new(2., Color32::from_rgb(135, 115, 190)),
                                    );
                                }
                            }
                            if n.kind == "composition_stack" {
                                for binding in &n.layer_inputs {
                                    let Some(source) = rects.get(&binding.node_id) else {
                                        continue;
                                    };
                                    let Some(index) = doc
                                        .composition()
                                        .layer_order
                                        .iter()
                                        .position(|layer| layer == &binding.layer_id)
                                    else {
                                        continue;
                                    };
                                    ui.painter().line_segment(
                                        [
                                            egui::pos2(source.right(), source.top() + 45.),
                                            egui::pos2(r.left(), r.top() + stack_port_y(index)),
                                        ],
                                        egui::Stroke::new(2., Color32::from_rgb(105, 180, 210)),
                                    );
                                }
                            }
                        }
                        for n in &mut g.nodes {
                            let r = rects[&n.id];
                            ui.allocate_rect(r, egui::Sense::hover());
                            let response = ui.interact(
                                Rect::from_min_size(r.min, egui::vec2(r.width(), 27.)),
                                ui.id().with((&n.id, "header")),
                                egui::Sense::click_and_drag(),
                            );
                            if response.dragged_by(egui::PointerButton::Middle) {
                                // Scene's background pan response is covered by
                                // node widgets. Preserve middle-pan over node
                                // headers without changing primary node drag.
                                header_pan_delta += response.drag_delta();
                            }
                            if response.clicked() {
                                self.authoring.nodes.select_graph_node(&n.id, ui.input(|i| i.modifiers));
                            }
                            if response.drag_started_by(egui::PointerButton::Primary) {
                                if !self.authoring.nodes.graph_selection.contains(&n.id) {
                                    self.authoring.nodes.select_graph_node(&n.id, egui::Modifiers::default());
                                }
                                let nodes = self.authoring.nodes.graph_selection.iter()
                                    .filter(|id| position_map.contains_key(*id))
                                    .cloned().collect::<std::collections::BTreeSet<_>>();
                                let positions = nodes.iter().filter_map(|id| position_map.get(id).map(|p| (id.clone(), *p))).collect::<std::collections::BTreeMap<_, _>>();
                                self.authoring.nodes.graph_drag = Some(super::node_editor::GraphNodeDrag {
                                    session: session_id,
                                    revision: self.session.revision(),
                                    composition: composition_id.clone(),
                                    primary: n.id.clone(),
                                    original: positions.clone(),
                                    positions,
                                });
                            }
                            if response.dragged_by(egui::PointerButton::Primary) {
                                // Scene reports local-coordinate deltas, so all selected nodes
                                // move together without changing their saved graph coordinates
                                // until release.
                                if let Some(drag) = self.authoring.nodes.graph_drag.as_mut()
                                    .filter(|drag| drag.primary == n.id && drag.session == session_id && drag.composition == composition_id)
                                {
                                    let delta = response.drag_delta();
                                    if delta != Vec2::ZERO {
                                        for (id, position) in &mut drag.positions {
                                            position[0] = (position[0] + delta.x).max(0.);
                                            position[1] = (position[1] + delta.y).max(0.);
                                            let key = format!("graph:{}:{}", composition_id, id);
                                            self.ux.prefs.node_positions.insert(key, *position);
                                        }
                                    }
                                }
                            }
                            if response.drag_stopped_by(egui::PointerButton::Primary) {
                                graph_layout_commit = self.authoring.nodes.graph_drag.take();
                            }
                            ui.painter().rect_filled(
                                r,
                                4.,
                                if self.authoring.nodes.graph_selection.contains(&n.id) {
                                    Color32::from_rgb(61, 51, 79)
                                } else {
                                    Color32::from_rgb(32, 36, 44)
                                },
                            );
                            ui.painter().text(
                                r.min + egui::vec2(8., 8.),
                                egui::Align2::LEFT_TOP,
                                &n.name,
                                egui::FontId::proportional(12.),
                                Color32::WHITE,
                            );
                            for (port, left, y, label) in [
                                (
                                    0,
                                    true,
                                    45.,
                                    if n.kind == "composite" {
                                        "Background"
                                    } else if n.kind == "stereo_views" {
                                        "Left View"
                                    } else if matches!(n.kind.as_str(), "matte" | "difference_matte" | "gradient_wipe" | "blend_image" | "compound_arithmetic" | "calculations" | "displacement_map" | "time_difference") {
                                        "Image / Layer"
                                    } else {
                                        "Source"
                                    },
                                ),
                                (
                                    1,
                                    true,
                                    68.,
                                    if n.kind == "composite" {
                                        "Foreground"
                                    } else if n.kind == "difference_matte" {
                                        "Reference Image"
                                    } else if n.kind == "stereo_views" {
                                        "Right View"
                                    } else if n.kind == "calculations" {
                                        "Optional Image"
                                    } else if n.kind == "compound_blur" {
                                        "Optional Blur Map"
                                    } else if n.kind == "color_link" {
                                        "Color Source"
                                    } else if n.kind == "environment_map" {
                                        "Environment Image"
                                    } else if n.kind == "texturize" {
                                        "Texture Image"
                                    } else if n.kind == "vector_blur" {
                                        "Optional Vector Map"
                                    } else if n.kind == "compound_arithmetic" {
                                        "Second Source"
                                    } else if n.kind == "blend_image" {
                                        "Blend With Image"
                                    } else if n.kind == "gradient_wipe" {
                                        "Gradient Image"
                                    } else if n.kind == "displacement_map" {
                                        "Displacement Image"
                                    } else if n.kind == "time_difference" {
                                        "Optional Reference"
                                    } else {
                                        "Matte Layer"
                                    },
                                ),
                                (
                                    2,
                                    false,
                                    45.,
                                    if contribution_candidates
                                        .iter()
                                        .any(|(node_id, _, _)| node_id == &n.id)
                                    {
                                        "Layer"
                                    } else {
                                        "Image"
                                    },
                                ),
                            ] {
                                let source_node = n.kind == "source" || n.kind == "layer_input";
                                let source_output_missing = source_node
                                    && n.layer
                                        .as_deref()
                                        .and_then(|id| graph::source_output(&doc, id))
                                        .is_none();
                                if (left && (source_node || n.kind == "composition_stack"))
                                    || (!left && source_output_missing)
                                    || (port == 1
                                        && !["composite", "matte", "difference_matte", "gradient_wipe", "blend_image", "compound_arithmetic", "calculations", "stereo_views", "compound_blur", "vector_blur", "texturize", "environment_map", "color_link", "displacement_map", "time_difference"].contains(&n.kind.as_str()))
                                    || (!left && n.kind == "output")
                                {
                                    continue;
                                }
                                let point = egui::pos2(
                                    if left { r.left() } else { r.right() },
                                    r.top() + y,
                                );
                                #[cfg(test)] {
                                    let global=ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(point,|t|t*point);
                                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("native-comp-port-test",n.id.as_str(),left)),global));
                                }
                                ui.painter().circle_filled(point, 5., Color32::LIGHT_BLUE);
                                ui.painter().text(
                                    point + egui::vec2(if left { 9. } else { -9. }, 0.),
                                    if left {
                                        egui::Align2::LEFT_CENTER
                                    } else {
                                        egui::Align2::RIGHT_CENTER
                                    },
                                    label,
                                    egui::FontId::proportional(10.),
                                    Color32::LIGHT_GRAY,
                                );
                                let response = ui.interact(
                                    Rect::from_center_size(point, egui::vec2(16., 16.)),
                                    ui.id().with((&n.id, port)),
                                    egui::Sense::click_and_drag(),
                                );
                                let released = left
                                    && ui.input(|i| i.pointer.primary_released())
                                    && response.hover_pos().is_some_and(|p| {
                                        Rect::from_center_size(point, Vec2::splat(16.)).contains(p)
                                    });
                                if response.clicked()
                                    || (!left && response.drag_started())
                                    || released
                                {
                                    if left {
                                        if let Some(source) =
                                            self.authoring.nodes.graph_connection.take()
                                        {
                                            connect = Some((n.id.clone(), port, Some(source)));
                                        }
                                    } else {
                                        self.authoring.nodes.graph_connection = Some(n.id.clone());
                                    }
                                }
                                if left {
                                    response.context_menu(|ui| {
                                        if ui.button("Disconnect").clicked() {
                                            connect = Some((n.id.clone(), port, None));
                                            ui.close();
                                        }
                                    });
                                }
                            }
                            if n.kind == "composition_stack" {
                                for (index, layer_id) in
                                    doc.composition().layer_order.iter().enumerate()
                                {
                                    let Some(layer) = doc
                                        .composition()
                                        .layers
                                        .iter()
                                        .find(|layer| &layer.id == layer_id)
                                    else {
                                        continue;
                                    };
                                    let point = egui::pos2(
                                        r.left(),
                                        r.top() + stack_port_y(index),
                                    );
                                    let bound = n
                                        .layer_inputs
                                        .iter()
                                        .any(|binding| binding.layer_id == *layer_id);
                                    let supported = graph::contribution_unavailable_reason(
                                        &doc, layer_id,
                                    )
                                    .is_none();
                                    ui.painter().circle_filled(
                                        point,
                                        4.,
                                        if !supported {
                                            Color32::DARK_GRAY
                                        } else if bound {
                                            Color32::LIGHT_BLUE
                                        } else {
                                            Color32::GRAY
                                        },
                                    );
                                    ui.painter().text(
                                        point + egui::vec2(8., 0.),
                                        egui::Align2::LEFT_CENTER,
                                        layer.name.chars().take(18).collect::<String>(),
                                        egui::FontId::proportional(9.),
                                        if supported {
                                            Color32::LIGHT_GRAY
                                        } else {
                                            Color32::DARK_GRAY
                                        },
                                    );
                                    let response = ui.interact(
                                        Rect::from_center_size(point, Vec2::splat(16.)),
                                        ui.id().with((&n.id, "layer-input", layer_id)),
                                        egui::Sense::click_and_drag(),
                                    );
                                    if !supported {
                                        if let Some(reason) = graph::contribution_unavailable_reason(&doc, layer_id) {
                                            response.clone().on_hover_text(reason);
                                        }
                                    }
                                    let released = ui.input(|input| input.pointer.primary_released())
                                        && response.hover_pos().is_some_and(|hover| {
                                            Rect::from_center_size(point, Vec2::splat(16.))
                                                .contains(hover)
                                        });
                                    if response.clicked() || released {
                                        if let Some(source_id) =
                                            self.authoring.nodes.graph_connection.take()
                                        {
                                            let matches_layer = contribution_candidates.iter().any(
                                                |(candidate_id, _, source_layer)| {
                                                    candidate_id == &source_id
                                                        && source_layer == layer_id
                                                },
                                            );
                                            if supported && matches_layer {
                                                connect_layer = Some((
                                                    n.id.clone(),
                                                    layer_id.clone(),
                                                    Some(source_id),
                                                ));
                                            } else {
                                                self.status = if !supported {
                                                    graph::contribution_unavailable_reason(
                                                        &doc, layer_id,
                                                    )
                                                    .unwrap_or("Layer input is not supported")
                                                    .to_owned()
                                                } else {
                                                    "Connect a processed Object Input branch bound to this same timeline layer.".into()
                                                };
                                            }
                                        } else {
                                            self.authoring.nodes.select_graph_node(&n.id, ui.input(|i| i.modifiers));
                                        }
                                    }
                                    response.context_menu(|ui| {
                                        if bound
                                            && ui
                                                .button("Disconnect processed layer")
                                                .clicked()
                                        {
                                            connect_layer = Some((
                                                n.id.clone(),
                                                layer_id.clone(),
                                                None,
                                            ));
                                            ui.close();
                                        }
                                    });
                                }
                            }
                        }
                        if let Some(start) = self
                            .authoring
                            .nodes
                            .graph_connection
                            .as_ref()
                            .and_then(|id| rects.get(id))
                        {
                            if let Some(p) = ui
                                .ctx()
                                .pointer_hover_pos()
                                .map(|point| scene_transform.inverse() * point)
                            {
                                ui.painter().line_segment(
                                    [egui::pos2(start.right(), start.top() + 45.), p],
                                    egui::Stroke::new(1., Color32::WHITE),
                                );
                            }
                        }
                    });
                if header_pan_delta != Vec2::ZERO {
                    scene_rect = scene_rect.translate(-header_pan_delta);
                }
            },
        );
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                view_id,
                GraphSceneView {
                    rect: scene_rect,
                    to_global: scene_transform,
                    min_zoom,
                },
            )
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.authoring.nodes.graph_connection = None;
            if let Some(drag) = self.authoring.nodes.graph_drag.take() {
                for (id, position) in drag.original {
                    self.ux
                        .prefs
                        .node_positions
                        .insert(format!("graph:{}:{}", drag.composition, id), position);
                }
                graph_layout_commit = None;
            }
        }
        if graph_layout_commit.is_some()
            && ui.input(|input| input.pointer.primary_released())
            && !ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|position| scene_viewport.intersect(ui.clip_rect()).contains(position))
        {
            if let Some(drag) = graph_layout_commit.take() {
                for (id, position) in drag.original {
                    self.ux
                        .prefs
                        .node_positions
                        .insert(format!("graph:{}:{}", drag.composition, id), position);
                }
            }
        }
        if let Some((id, port, source)) = connect {
            if let Some(n) = g.nodes.iter_mut().find(|n| n.id == id) {
                if port == 0 {
                    n.source = source;
                } else {
                    n.secondary = source;
                }
            }
        }
        if let Some((stack_id, layer_id, source_id)) = connect_layer {
            if let Some(stack) = g
                .nodes
                .iter_mut()
                .find(|node| node.id == stack_id && node.kind == "composition_stack")
            {
                stack
                    .layer_inputs
                    .retain(|binding| binding.layer_id != layer_id);
                if let Some(source_id) = source_id {
                    stack.layer_inputs.push(graph::LayerInputBinding {
                        layer_id,
                        node_id: source_id,
                    });
                }
            }
        }
        let mut document_changed = false;
        if let Some(drag) = graph_layout_commit {
            let latest = self.session.snapshot();
            if latest.session_id == drag.session
                && latest.revision == drag.revision
                && latest.document.composition().id == drag.composition
                && doc.composition().id == drag.composition
            {
                let history_before = self.session.history().current;
                let mut after_positions = position_map.clone();
                after_positions.extend(drag.positions.clone());
                for node in &mut g.nodes {
                    if let Some(position) = after_positions.get(&node.id) {
                        node.position = *position;
                    }
                }
                let history = &mut self.authoring.nodes.graph_layout_history;
                history.retain(|(session, composition, index), _| {
                    *session != drag.session
                        || composition != &drag.composition
                        || *index <= history_before
                });
                history.insert(
                    (drag.session, drag.composition.clone(), history_before),
                    position_map.clone(),
                );
                history.insert(
                    (drag.session, drag.composition.clone(), history_before + 1),
                    after_positions,
                );
                while history.len() > 512 {
                    if let Some(first) = history.keys().next().cloned() {
                        history.remove(&first);
                    }
                }
            } else {
                for (id, position) in drag.original {
                    self.ux
                        .prefs
                        .node_positions
                        .insert(format!("graph:{}:{}", drag.composition, id), position);
                }
            }
        }
        if g != before {
            match commit_composition_graph_edit(&doc, &composition_id, &before, &g) {
                Ok(candidate) => {
                    doc = candidate;
                    document_changed = true;
                }
                Err(error) => self.status = error,
            }
        }
        if let Some(edit) = source_layer_edit {
            let was_add = matches!(&edit, SourceLayerEdit::Add { .. });
            let (node_id, instance_layer, source_composition, edit_session, edit_revision, parent) =
                match &edit {
                    SourceLayerEdit::Add {
                        node,
                        instance_layer,
                        source_composition,
                        session,
                        revision,
                        parent,
                        ..
                    }
                    | SourceLayerEdit::Reorder {
                        node,
                        instance_layer,
                        source_composition,
                        session,
                        revision,
                        parent,
                        ..
                    } => (
                        node.clone(),
                        instance_layer.clone(),
                        source_composition.clone(),
                        *session,
                        *revision,
                        parent.clone(),
                    ),
                };
            let latest = self.session.snapshot();
            let binding_still_matches = latest.session_id == edit_session
                && latest.revision == edit_revision
                && doc.composition().id == parent
                && g.nodes.iter().any(|node| {
                    node.id == node_id
                        && node.kind == "source"
                        && node.layer.as_deref() == Some(instance_layer.as_str())
                })
                && doc.composition().layers.iter().any(|layer| {
                    layer.id == instance_layer
                        && layer.source.as_deref() == Some(source_composition.as_str())
                });
            if binding_still_matches {
                let result = match edit {
                    SourceLayerEdit::Add { source, .. } => {
                        graph::add_layer_input_to_composition(&doc, &source_composition, &source)
                            .map(|(_, candidate)| candidate)
                    }
                    SourceLayerEdit::Reorder { layer, gap, .. } => {
                        graph::reordered_composition_document(
                            &doc,
                            &source_composition,
                            &layer,
                            gap,
                        )
                    }
                };
                match result {
                    Ok(candidate) => {
                        if was_add
                            && graph::get_for_composition(&doc, &source_composition)
                                .is_some_and(|child| child.enabled)
                        {
                            self.status = "Added to the shared source composition. Connect its new Object Input in the source graph to render it.".into();
                        }
                        doc = candidate;
                        document_changed = true;
                    }
                    Err(error) => self.status = error.to_string(),
                }
            } else {
                self.status =
                    "Source composition changed during the edit; retry the operation.".into();
            }
        }
        if document_changed {
            match doc.validate() {
                Ok(()) => {
                    self.replace_project(doc);
                    if disconnected_missing_binding {
                        self.status = "Disconnected the missing layer input.".into();
                    }
                }
                Err(error) => self.status = error.to_string(),
            }
        }
        if let Some(order) = pending_order {
            // Commit after any graph document replacement above, so the graph
            // edit cannot overwrite the order changed by this drop.
            let current = self.session.snapshot().document;
            if current.composition().id == composition_id
                && current.composition().layer_order.len() == order.len()
                && order
                    .iter()
                    .all(|id| current.composition().layers.iter().any(|l| &l.id == id))
            {
                self.apply(vec![Command::LayerOrder { value: order }]);
            }
        }
        if graph_selection_before_ui != self.authoring.nodes.graph_selection {
            let latest = self.session.snapshot().document;
            self.sync_graph_inputs_to_timeline(&latest, &g);
        }
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                sync_id,
                SelectionSync {
                    session: session_id,
                    composition: composition_id.clone(),
                    layers: self.selected_ids(),
                    primary_layer: self.selected.clone(),
                    nodes: self.authoring.nodes.graph_selection.clone(),
                    primary_node: self.authoring.nodes.graph_selected.clone(),
                },
            );
        });
    }
}

#[cfg(test)]
mod graph_edit_commit_tests {
    use super::*;
    use aetherflow_headless::{editor, workflows as wf};

    #[test]
    fn generated_effect_inspector_keys_sample_on_composition_clock_and_write_through() {
        use aetherflow_headless::document::{Key, Time, Track};

        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = studio.session.snapshot().document;
        editor::feature(&mut doc, "image-effects.v1");
        editor::feature(&mut doc, "color-effects.v1");
        let outer_composition = doc.composition().id.clone();
        doc.composition_mut().fps = Time::new(30_000, 1_001).unwrap();

        let mut workflow = wf::new_workflow("graph-effect-key-ui", "Graph effect key UI");
        workflow.fps = 12;
        workflow.width = 16;
        workflow.height = 16;
        workflow.frames = 12;
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &outer_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);

        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);

        let mut effect_node = wf::new_node(&workflow, "effect:gradient");
        effect_node.inputs = vec![None];
        let effect_id = effect_node.id.clone();
        let effect = effect_node.effect.as_mut().unwrap();
        for (property, start, end) in [
            ("amount", 0.2, 0.8),
            ("redA", 0.0, 1.0),
            ("greenA", 1.0, 0.0),
            ("blueA", 0.25, 0.75),
        ] {
            effect.animation.insert(
                property.into(),
                Track {
                    property: property.into(),
                    interpolation: "linear".into(),
                    keys: vec![
                        Key {
                            time: Time::new(0, 1).unwrap(),
                            value: serde_json::json!(start),
                            tangents: None,
                        },
                        Key {
                            time: Time::new(1, 1).unwrap(),
                            value: serde_json::json!(end),
                            tangents: None,
                        },
                    ],
                },
            );
        }
        workflow.nodes.push(effect_node);
        wf::connect(
            &mut workflow,
            &effect_id,
            0,
            Some(wf::Link {
                node: source_id,
                port: "Image".into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        doc = wf::connect_timeline_input(&doc, &workflow.id, &target_id, 0, &effect_id, "Image")
            .unwrap();
        // A second socket compiles another graph mirror for the same canonical
        // node. Editing either mirror must rebuild both from the workflow Book.
        doc = wf::connect_timeline_input(&doc, &workflow.id, &target_id, 1, &effect_id, "Image")
            .unwrap();
        let bridges = wf::timeline_bridges(&doc).unwrap().bridges;
        assert_eq!(bridges.len(), 2);
        let generated = bridges[0].generated_composition.clone();
        doc.active_composition = Some(generated.clone());
        doc.validate().unwrap();
        studio.replace_project(doc);
        studio.frame = 7;

        let frame_time = Time::new(7_007, 30_000).unwrap();
        assert_ne!(frame_time, Time::new(7, workflow.fps as i64).unwrap());
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 900.));
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let draw = |studio: &mut Studio, events: Vec<egui::Event>| {
            ctx.data_mut(|data| {
                data.remove::<Vec<Rect>>(egui::Id::new("compact_transform_key_rects"));
            });
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| studio.composition_nodes(ui));
                },
            );
            output.textures_delta.clear();
            output
        };
        let key_toggle = |output: &egui::FullOutput, label: &str| {
            let (label_center, row_clip) = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        let center = text.pos + text.galley.size() * 0.5;
                        (shape.clip_rect.contains(center) && screen.contains(center))
                            .then_some((center, shape.clip_rect))
                    }
                    _ => None,
                })
                .min_by(|a, b| a.0.y.total_cmp(&b.0.y))
                .unwrap_or_else(|| panic!("missing graph effect row {label}"));
            ctx.data(|data| {
                data.get_temp::<Vec<Rect>>(egui::Id::new("compact_transform_key_rects"))
                    .unwrap_or_default()
            })
            .into_iter()
            .map(|rect| rect.center())
            .filter(|center| {
                row_clip.contains(*center)
                    && screen.contains(*center)
                    && (center.y - label_center.y).abs() < 10.
            })
            .min_by(|a, b| {
                (a.x - label_center.x)
                    .abs()
                    .total_cmp(&(b.x - label_center.x).abs())
            })
            .unwrap_or_else(|| panic!("missing visible {label} key response"))
        };
        let click = |studio: &mut Studio, position: egui::Pos2| {
            let pointer = egui::Event::PointerMoved(position);
            let event = |pressed| egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw(studio, vec![pointer.clone(), event(true)]);
            draw(studio, vec![pointer, event(false)]);
        };

        // Establish this composition's graph-selection context before choosing
        // a node; composition_nodes intentionally clears stale cross-graph UI state.
        draw(&mut studio, vec![]);
        studio.authoring.nodes.graph_selected = Some(effect_id.clone());
        studio.authoring.nodes.graph_selection = [effect_id.clone()].into_iter().collect();
        let output = draw(&mut studio, vec![]);
        let amount_toggle = key_toggle(&output, "Blend With Original");
        click(&mut studio, amount_toggle);
        let output = draw(&mut studio, vec![]);
        let color_toggle = key_toggle(&output, "Start Color");
        click(&mut studio, color_toggle);

        let committed = studio.session.snapshot().document;
        let book = wf::read(&committed).unwrap();
        let canonical = book.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        let amount_key = canonical.animation["amount"]
            .keys
            .iter()
            .find(|key| key.time == frame_time)
            .unwrap();
        let expected_amount = 0.2 + (0.8 - 0.2) * frame_time.seconds();
        assert!((amount_key.value.as_f64().unwrap() - expected_amount).abs() < 1e-12);
        for (property, expected) in [
            ("redA", frame_time.seconds()),
            ("greenA", 1. - frame_time.seconds()),
            ("blueA", 0.25 + 0.5 * frame_time.seconds()),
        ] {
            assert!(
                canonical.animation[property]
                    .keys
                    .iter()
                    .any(|key| key.time == frame_time),
                "{property} did not receive the Start Color key; keys={:?}",
                canonical.animation[property].keys
            );
            let value = canonical.animation[property]
                .keys
                .iter()
                .find(|key| key.time == frame_time)
                .unwrap()
                .value
                .as_f64()
                .unwrap();
            assert!((value - expected).abs() < 1e-12);
        }
        for bridge in &bridges {
            let mirror = graph::get_for_composition(&committed, &bridge.generated_composition)
                .unwrap()
                .nodes
                .into_iter()
                .find(|node| node.id == effect_id)
                .unwrap()
                .effect
                .unwrap();
            assert_eq!(&mirror, canonical);
        }

        let serialized = committed.serialize().unwrap();
        let reopened = Document::parse(&serialized).unwrap();
        assert_eq!(wf::read(&reopened).unwrap(), book);
        studio.session.undo(studio.session.revision()).unwrap();
        let undone = wf::read(&studio.session.snapshot().document).unwrap();
        let undone_effect = undone.workflows[0]
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .effect
            .as_ref()
            .unwrap();
        assert!(!undone_effect.animation["redA"]
            .keys
            .iter()
            .any(|key| key.time == frame_time));
        assert!(undone_effect.animation["amount"]
            .keys
            .iter()
            .any(|key| key.time == frame_time));
        studio.session.redo(studio.session.revision()).unwrap();
        assert_eq!(wf::read(&studio.session.snapshot().document).unwrap(), book);
    }

    fn bridged_effect_document() -> (aetherflow_headless::document::Document, String, String) {
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        let target_composition = doc.composition().id.clone();
        let mut workflow = wf::new_workflow("commit-test-flow", "Commit Test");
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_id = target.id.clone();
        workflow.nodes.push(target);
        let mut source = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut source, &doc.assets[0].id).unwrap();
        let source_id = source.id.clone();
        workflow.nodes.push(source);
        let mut effect = wf::new_node(&workflow, "effect:invert");
        effect.inputs = vec![Some(wf::Link {
            node: source_id,
            port: "Image".into(),
        })];
        let effect_id = effect.id.clone();
        workflow.nodes.push(effect);
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow],
            },
        )
        .unwrap();
        let doc = wf::connect_timeline_input(
            &doc,
            "commit-test-flow",
            &target_id,
            0,
            &effect_id,
            "Image",
        )
        .unwrap();
        let generated = wf::timeline_bridges(&doc).unwrap().bridges[0]
            .generated_composition
            .clone();
        (doc, generated, effect_id)
    }

    #[test]
    fn graph_output_instance_uses_stable_inner_wrapper_and_preserves_timeline_row() {
        use aetherflow_headless::workflows::Instance;

        let (mut doc, generated, effect_id) = bridged_effect_document();
        let bridge = wf::timeline_bridges(&doc).unwrap().bridges[0].clone();
        let original_wrapper_count = doc.compositions.len();
        let row = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == bridge.layer_id)
            .unwrap();
        row.position = [19., 23.];
        row.opacity = 0.73;
        row.timing = Some(aetherflow_headless::document::LayerTiming {
            start: aetherflow_headless::document::Time::new(3, 24).unwrap(),
            in_point: aetherflow_headless::document::Time::new(5, 24).unwrap(),
            out_point: aetherflow_headless::document::Time::new(17, 24).unwrap(),
        });
        editor::feature(&mut doc, "layer-timing.v1");
        doc.validate().unwrap();
        let row_before = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == bridge.layer_id)
            .unwrap()
            .clone();

        let mut book = wf::read(&doc).unwrap();
        let output = book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap();
        output.instance = Instance {
            offset: [31., -12.],
            transform: aetherflow_headless::document::Transform {
                rotation: 17.,
                scale: [1.4, 0.8],
                anchor: [0.3, 0.7],
            },
            opacity: 0.61,
        };
        wf::store(&mut doc, &book).unwrap();
        let refreshed = wf::connect_timeline_input(
            &doc,
            &bridge.workflow_id,
            &bridge.target_node,
            bridge.input,
            &bridge.source_node,
            &bridge.source_port,
        )
        .unwrap();
        let refreshed_bridge = wf::timeline_bridges(&refreshed).unwrap().bridges[0].clone();
        let wrapper_id = refreshed_bridge.instance_composition.as_deref().unwrap();
        let inner_id = refreshed_bridge.instance_layer.as_deref().unwrap();
        assert_eq!(refreshed_bridge.generated_composition, generated);
        assert_eq!(refreshed.compositions.len(), original_wrapper_count + 1);
        let row_after = refreshed
            .compositions
            .iter()
            .find(|composition| composition.id == bridge.target_composition)
            .unwrap()
            .layers
            .iter()
            .find(|layer| layer.id == bridge.layer_id)
            .unwrap();
        assert_eq!(row_after.source.as_deref(), Some(wrapper_id));
        let mut expected_row = row_before.clone();
        expected_row.source = Some(wrapper_id.to_string());
        assert_eq!(row_after, &expected_row);
        let wrapper = refreshed
            .compositions
            .iter()
            .find(|composition| composition.id == wrapper_id)
            .unwrap();
        let inner = wrapper
            .layers
            .iter()
            .find(|layer| layer.id == inner_id)
            .unwrap();
        assert_eq!(inner.source.as_deref(), Some(generated.as_str()));
        assert_eq!(inner.position, [31., -12.]);
        assert_eq!(inner.opacity, 0.61);
        assert_eq!(inner.transform.rotation, 17.);
        assert_eq!(inner.transform.scale, [1.4, 0.8]);
        assert_eq!(inner.transform.anchor, [0.3, 0.7]);

        let serialized = refreshed.serialize().unwrap();
        let reopened = aetherflow_headless::document::Document::parse(&serialized).unwrap();
        reopened.validate().unwrap();
        let reopened_bridge = wf::timeline_bridges(&reopened).unwrap().bridges[0].clone();
        assert_eq!(
            reopened_bridge.instance_composition.as_deref(),
            Some(wrapper_id)
        );
        let mut tampered = reopened.clone();
        tampered
            .compositions
            .iter_mut()
            .find(|composition| composition.id == wrapper_id)
            .unwrap()
            .layers[0]
            .position[0] += 1.;
        assert!(tampered.validate().is_err());

        let mut repeated_book = wf::read(&reopened).unwrap();
        repeated_book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap()
            .instance
            .offset = [40., 22.];
        let mut repeated = reopened.clone();
        wf::store(&mut repeated, &repeated_book).unwrap();
        let repeated = wf::connect_timeline_input(
            &repeated,
            &bridge.workflow_id,
            &bridge.target_node,
            bridge.input,
            &bridge.source_node,
            &bridge.source_port,
        )
        .unwrap();
        let repeated_bridge = wf::timeline_bridges(&repeated).unwrap().bridges[0].clone();
        assert_eq!(
            repeated_bridge.instance_composition.as_deref(),
            Some(wrapper_id)
        );
        assert_eq!(repeated_bridge.instance_layer.as_deref(), Some(inner_id));
        let repeated_wrapper = repeated
            .compositions
            .iter()
            .find(|composition| composition.id == wrapper_id)
            .unwrap();
        let repeated_inner = repeated_wrapper
            .layers
            .iter()
            .find(|layer| layer.id == inner_id)
            .unwrap();
        assert_eq!(repeated_inner.position, [40., 22.]);
        let repeated_row = repeated
            .compositions
            .iter()
            .find(|composition| composition.id == bridge.target_composition)
            .unwrap()
            .layers
            .iter()
            .find(|layer| layer.id == bridge.layer_id)
            .unwrap();
        assert_eq!(repeated_row, &expected_row);

        let mut reset_book = wf::read(&repeated).unwrap();
        reset_book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap()
            .instance = Instance::default();
        let mut reset = repeated;
        wf::store(&mut reset, &reset_book).unwrap();
        let mut reset = wf::connect_timeline_input(
            &reset,
            &bridge.workflow_id,
            &bridge.target_node,
            bridge.input,
            &bridge.source_node,
            &bridge.source_port,
        )
        .unwrap();
        let reset_bridge = wf::timeline_bridges(&reset).unwrap().bridges[0].clone();
        assert!(reset_bridge.instance_composition.is_none());
        assert!(reset_bridge.instance_layer.is_none());
        assert!(!reset
            .compositions
            .iter()
            .any(|composition| composition.id == wrapper_id));
        let reset_row = reset
            .compositions
            .iter()
            .find(|composition| composition.id == bridge.target_composition)
            .unwrap()
            .layers
            .iter()
            .find(|layer| layer.id == bridge.layer_id)
            .unwrap();
        assert_eq!(reset_row.source.as_deref(), Some(generated.as_str()));
        assert_eq!(reset_row.position, row_before.position);
        assert_eq!(reset_row.opacity, row_before.opacity);
        assert_eq!(reset_row.timing, row_before.timing);

        let object_id = wf::read(&reset).unwrap().workflows[0]
            .nodes
            .iter()
            .find(|node| node.kind == "object")
            .unwrap()
            .id
            .clone();
        let mut object_book = wf::read(&reset).unwrap();
        let object_node = object_book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == object_id)
            .unwrap();
        object_node.instance.offset = [5., 6.];
        let object_item = object_node.item.clone().unwrap();
        let object_size = reset
            .assets
            .iter()
            .find(|asset| asset.id == object_item)
            .unwrap()
            .size;
        wf::store(&mut reset, &object_book).unwrap();
        let direct_object = wf::connect_timeline_input(
            &reset,
            &bridge.workflow_id,
            &bridge.target_node,
            bridge.input,
            &object_id,
            "Layer",
        )
        .unwrap();
        let direct_bridge = wf::timeline_bridges(&direct_object).unwrap().bridges[0].clone();
        assert!(direct_bridge.instance_composition.is_none());
        assert!(direct_bridge.instance_layer.is_none());
        let direct_generated = direct_object
            .compositions
            .iter()
            .find(|composition| composition.id == direct_bridge.generated_composition)
            .unwrap();
        let object_layer = direct_generated
            .layers
            .iter()
            .find(|layer| layer.source.as_deref() == Some(object_item.as_str()))
            .unwrap();
        let target = direct_object
            .compositions
            .iter()
            .find(|composition| composition.id == bridge.target_composition)
            .unwrap();
        assert_eq!(
            object_layer.position,
            [
                (target.width as f64 - object_size[0]) / 2. + 5.,
                (target.height as f64 - object_size[1]) / 2. + 6.,
            ]
        );
    }

    #[test]
    #[ignore = "native GPU gate: a translated graph output must move an independent solid-alpha witness"]
    fn graph_output_instance_translation_moves_known_gpu_pixel() {
        use aetherflow_headless::{
            document::{ProjectItem, Time},
            render,
            workflows::Instance,
        };

        let _gpu_effects = crate::enable_example_gpu_effects_for_tests();
        let mut doc = editor::blank();
        let target_composition = doc.composition().id.clone();
        {
            let target = doc.composition_mut();
            target.width = 16;
            target.height = 16;
            target.layers.clear();
            target.layer_order.clear();
        }
        let solid_id = "workflow-instance-gpu-solid".to_string();
        doc.assets.push(ProjectItem {
            primitive: None,
            path_geometry: None,
            id: solid_id.clone(),
            name: "Known opaque green".into(),
            kind: "solid".into(),
            size: [4., 4.],
            color_linear: [0., 1., 0., 1.],
            shape: None,
            path: None,
            duration: None,
        });
        editor::feature(&mut doc, "project-items.v1");
        let mut workflow = wf::new_workflow("instance-gpu-oracle", "Instance GPU Oracle");
        workflow.width = 16;
        workflow.height = 16;
        workflow.frames = 1;
        let mut target = wf::new_node(&workflow, "composition");
        wf::bind(&doc, &mut target, &target_composition).unwrap();
        let target_node = target.id.clone();
        workflow.nodes.push(target);
        let mut object = wf::new_node(&workflow, "object");
        wf::bind(&doc, &mut object, &solid_id).unwrap();
        let object_node = object.id.clone();
        workflow.nodes.push(object);
        let effect = wf::new_node(&workflow, "effect:invert");
        let effect_node = effect.id.clone();
        workflow.nodes.push(effect);
        wf::connect_in_document(
            &doc,
            &mut workflow,
            &effect_node,
            0,
            Some(wf::Link {
                node: object_node,
                port: "Layer".into(),
            }),
        )
        .unwrap();
        wf::store(
            &mut doc,
            &wf::Book {
                version: 1,
                workflows: vec![workflow.clone()],
            },
        )
        .unwrap();
        let baseline =
            wf::connect_timeline_input(&doc, &workflow.id, &target_node, 0, &effect_node, "Image")
                .unwrap();
        let mut moved_book = wf::read(&baseline).unwrap();
        moved_book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_node)
            .unwrap()
            .instance = Instance {
            offset: [3., 0.],
            ..Instance::default()
        };
        let mut moved = baseline.clone();
        wf::store(&mut moved, &moved_book).unwrap();
        let moved = wf::connect_timeline_input(
            &moved,
            &workflow.id,
            &target_node,
            0,
            &effect_node,
            "Image",
        )
        .unwrap();
        let time = Time::new(0, 1).unwrap();
        let baseline = render::at_time_gpu_cancelable(&baseline, time, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        let moved = render::at_time_gpu_cancelable(&moved, time, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!((baseline.width, baseline.height), (16, 16));
        assert_eq!((moved.width, moved.height), (16, 16));
        let alpha_at = |image: &aetherflow_headless::render::Image, x: usize, y: usize| {
            image.pixels[y * image.width as usize + x][3]
        };
        // The opaque 4×4 source is centered at (6,6); a +3px graph-output
        // translation must expose the known alpha at (9,6) and clear (6,6).
        assert!(alpha_at(&baseline, 6, 6) > 0.99);
        assert!(alpha_at(&moved, 9, 6) > 0.99);
        assert!(alpha_at(&moved, 6, 6) < 0.01);
    }

    #[test]
    fn workflow_effect_commit_preserves_layout_and_refusal_does_not_leak_graph() {
        let (doc, generated, effect_id) = bridged_effect_document();
        let before = graph::get_for_composition(&doc, &generated).unwrap();
        let mut after = before.clone();
        let node = after
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap();
        node.effect.as_mut().unwrap().amount = 0.42;
        node.position[0] += 17.0;
        let committed = commit_composition_graph_edit(&doc, &generated, &before, &after).unwrap();
        let committed_graph = graph::get_for_composition(&committed, &generated).unwrap();
        let committed_node = committed_graph
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap();
        assert_eq!(
            committed_node.position,
            after
                .nodes
                .iter()
                .find(|n| n.id == effect_id)
                .unwrap()
                .position
        );
        assert_eq!(committed_node.effect.as_ref().unwrap().amount, 0.42);

        let mut rejected = after.clone();
        rejected.enabled = !rejected.enabled;
        assert!(commit_composition_graph_edit(&doc, &generated, &before, &rejected).is_err());
        let mut mixed = after.clone();
        mixed
            .nodes
            .iter_mut()
            .find(|node| node.kind == "source")
            .unwrap()
            .effect = Some(aetherflow_headless::effects::default_effect("invert"));
        assert!(commit_composition_graph_edit(&doc, &generated, &before, &mixed).is_err());
        let mut removed_mirror = before.clone();
        removed_mirror.nodes.retain(|node| node.id != effect_id);
        assert!(commit_composition_graph_edit(&doc, &generated, &before, &removed_mirror).is_err());
        let mut added_node = before.clone();
        added_node
            .nodes
            .push(graph::new_node(&added_node, "passthrough"));
        assert!(commit_composition_graph_edit(&doc, &generated, &before, &added_node).is_err());
        let mut later_same_frame_edit = doc.clone();
        later_same_frame_edit
            .extensions
            .insert("test.concurrent-edit".into(), serde_json::json!(true));
        assert_eq!(
            graph::get_for_composition(&later_same_frame_edit, &generated).unwrap(),
            before
        );
    }

    #[test]
    fn manual_graph_effect_edits_keep_normal_combined_graph_behavior() {
        let mut doc = editor::blank();
        let composition_id = doc.composition().id.clone();
        let mut before = graph::Graph {
            enabled: true,
            nodes: vec![],
        };
        let mut effect_node = graph::new_node(&before, "effect");
        effect_node.effect = Some(aetherflow_headless::effects::default_effect("invert"));
        before.nodes.push(effect_node);
        graph::store_for_composition(&mut doc, &composition_id, &before);
        let mut after = before.clone();
        after.enabled = false;
        after.nodes[0].effect.as_mut().unwrap().amount = 0.6;
        let committed =
            commit_composition_graph_edit(&doc, &composition_id, &before, &after).unwrap();
        assert_eq!(
            graph::get_for_composition(&committed, &composition_id).unwrap(),
            after
        );
    }

    #[test]
    fn malformed_graph_output_wrapper_source_is_rejected() {
        use aetherflow_headless::workflows::Instance;

        let (mut doc, _, effect_id) = bridged_effect_document();
        let bridge = wf::timeline_bridges(&doc).unwrap().bridges[0].clone();
        let mut book = wf::read(&doc).unwrap();
        book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap()
            .instance = Instance {
            offset: [11.0, 0.0],
            ..Instance::default()
        };
        wf::store(&mut doc, &book).unwrap();
        let doc = wf::connect_timeline_input(
            &doc,
            &bridge.workflow_id,
            &bridge.target_node,
            bridge.input,
            &bridge.source_node,
            &bridge.source_port,
        )
        .unwrap();
        let wrapper_id = wf::timeline_bridges(&doc).unwrap().bridges[0]
            .instance_composition
            .clone()
            .unwrap();
        let mut malformed = doc;
        let wrapper = malformed
            .compositions
            .iter_mut()
            .find(|composition| composition.id == wrapper_id)
            .unwrap();
        wrapper.layers[0].source = Some("missing-generated-source".into());
        assert!(malformed.validate().is_err());
    }

    #[test]
    fn resetting_instance_keeps_wrapper_referenced_by_another_timeline_row() {
        use aetherflow_headless::workflows::Instance;

        let (mut doc, _, effect_id) = bridged_effect_document();
        let bridge = wf::timeline_bridges(&doc).unwrap().bridges[0].clone();
        let mut book = wf::read(&doc).unwrap();
        book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap()
            .instance = Instance {
            offset: [9.0, 0.0],
            ..Instance::default()
        };
        wf::store(&mut doc, &book).unwrap();
        doc = wf::connect_timeline_input(
            &doc,
            &bridge.workflow_id,
            &bridge.target_node,
            bridge.input,
            &bridge.source_node,
            &bridge.source_port,
        )
        .unwrap();
        let wrapper_id = wf::timeline_bridges(&doc).unwrap().bridges[0]
            .instance_composition
            .clone()
            .unwrap();
        let (_, command) = editor::instance(&doc, &wrapper_id).unwrap();
        let aetherflow_headless::session::Command::ReplaceDocument { document } = command else {
            panic!("expected an instance document edit");
        };
        doc = document;

        let mut book = wf::read(&doc).unwrap();
        book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap()
            .instance = Instance::default();
        wf::store(&mut doc, &book).unwrap();

        let bridge = &wf::timeline_bridges(&doc).unwrap().bridges[0];
        assert!(bridge.instance_composition.is_none());
        assert!(doc
            .compositions
            .iter()
            .any(|composition| composition.id == wrapper_id));
        assert!(doc
            .compositions
            .iter()
            .flat_map(|composition| &composition.layers)
            .any(|layer| layer.source.as_deref() == Some(wrapper_id.as_str())));
        doc.validate().unwrap();
    }

    #[test]
    fn graph_output_wrapper_creation_over_global_composition_limit_is_atomic() {
        use aetherflow_headless::workflows::Instance;

        let (mut doc, _, effect_id) = bridged_effect_document();
        doc.validate().unwrap();
        let template = doc.compositions[0].clone();
        while doc.compositions.len() < 32 {
            let index = doc.compositions.len();
            let id = format!("unreferenced-capacity-{index}");
            let mut extra = template.clone();
            extra.id = id.clone();
            extra.name = id;
            extra.layers.clear();
            extra.layer_order.clear();
            doc.compositions.push(extra);
        }
        assert_eq!(doc.compositions.len(), 32);
        doc.validate().unwrap();
        let original = doc.serialize().unwrap();

        let mut book = wf::read(&doc).unwrap();
        book.workflows[0]
            .nodes
            .iter_mut()
            .find(|node| node.id == effect_id)
            .unwrap()
            .instance = Instance {
            offset: [30.0, 0.0],
            ..Instance::default()
        };
        let error = wf::store(&mut doc, &book).unwrap_err();
        assert!(
            error.contains("complex") || error.contains("composition"),
            "{error}"
        );
        assert_eq!(doc.serialize().unwrap(), original);
        assert!(wf::timeline_bridges(&doc).unwrap().bridges[0]
            .instance_composition
            .is_none());
    }
}
