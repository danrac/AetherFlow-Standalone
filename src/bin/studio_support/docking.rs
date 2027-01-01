use super::*;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Node {
    Stack(Vec<String>),
    Split {
        vertical: bool,
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}
impl Default for Node {
    fn default() -> Self {
        Self::Split {
            vertical: true,
            ratio: 0.68,
            a: Box::new(Self::Split {
                vertical: false,
                ratio: 0.21,
                a: Box::new(Self::Stack(vec!["Project".into()])),
                b: Box::new(Self::Split {
                    vertical: false,
                    ratio: 0.56,
                    a: Box::new(Self::Stack(vec!["Composition".into()])),
                    b: Box::new(Self::Split {
                        vertical: false,
                        ratio: 0.62,
                        a: Box::new(Self::Split {
                            vertical: true,
                            ratio: 0.54,
                            a: Box::new(Self::Stack(vec!["Node Editor".into()])),
                            b: Box::new(Self::Stack(vec!["Creative Assistant".into()])),
                        }),
                        b: Box::new(Self::Stack(vec![
                            "Preview".into(),
                            "Properties".into(),
                            "Alignment".into(),
                            "Font".into(),
                            "Effects".into(),
                            "Item viewer".into(),
                        ])),
                    }),
                }),
            }),
            b: Box::new(Self::Stack(vec!["Timeline".into(), "Render Queue".into()])),
        }
    }
}
impl Node {
    fn contains(&self, name: &str) -> bool {
        match self {
            Self::Stack(names) => names.iter().any(|n| n == name),
            Self::Split { a, b, .. } => a.contains(name) || b.contains(name),
        }
    }
    fn remove(self, name: &str) -> Option<Self> {
        match self {
            Self::Stack(mut names) => {
                names.retain(|n| n != name);
                (!names.is_empty()).then_some(Self::Stack(names))
            }
            Self::Split {
                vertical,
                ratio,
                a,
                b,
            } => match (a.remove(name), b.remove(name)) {
                (Some(a), Some(b)) => Some(Self::Split {
                    vertical,
                    ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                }),
                (Some(a), None) | (None, Some(a)) => Some(a),
                _ => None,
            },
        }
    }
    fn insert(&mut self, target: &str, name: String, edge: u8) -> bool {
        match self {
            Self::Stack(names) if names.iter().any(|n| n == target) => {
                if edge == 4 {
                    names.push(name);
                } else {
                    let previous = self.clone();
                    let added = Self::Stack(vec![name]);
                    let (a, b) = if edge == 0 || edge == 2 {
                        (added, previous)
                    } else {
                        (previous, added)
                    };
                    *self = Self::Split {
                        vertical: edge >= 2,
                        ratio: 0.5,
                        a: Box::new(a),
                        b: Box::new(b),
                    };
                }
                true
            }
            Self::Split { a, b, .. } => {
                a.insert(target, name.clone(), edge) || b.insert(target, name, edge)
            }
            _ => false,
        }
    }
}
#[cfg(test)]
#[test]
fn fresh_workspace_places_creative_assistant_directly_below_node_editor() {
    fn check(node:&Node)->bool {
        match node {
            Node::Split{vertical,a,b,..} => {
                (*vertical && matches!(a.as_ref(),Node::Stack(panels) if panels==&["Node Editor"])
                    && matches!(b.as_ref(),Node::Stack(panels) if panels==&["Creative Assistant"]))
                    || check(a) || check(b)
            }
            Node::Stack(_) => false,
        }
    }
    let default=Node::default();
    assert!(check(&default));
    assert!(default.contains("Composition") && default.contains("Timeline"));
    let restored:Node=serde_json::from_value(serde_json::to_value(&default).unwrap()).unwrap();
    assert!(check(&restored));
}

fn drop_edge(rect: Rect, pos: egui::Pos2) -> u8 {
    let x = (pos.x - rect.left()) / rect.width();
    let y = (pos.y - rect.top()) / rect.height();
    if x < 0.22 {
        0
    } else if x > 0.78 {
        1
    } else if y < 0.22 {
        2
    } else if y > 0.78 {
        3
    } else {
        4
    }
}
fn drop_rect(rect: Rect, edge: u8) -> Rect {
    match edge {
        0 => Rect::from_min_max(rect.min, egui::pos2(rect.center().x, rect.bottom())),
        1 => Rect::from_min_max(egui::pos2(rect.center().x, rect.top()), rect.max),
        2 => Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.center().y)),
        3 => Rect::from_min_max(egui::pos2(rect.left(), rect.center().y), rect.max),
        _ => rect.shrink(6.),
    }
}
impl Studio {
    pub(super) fn docked_workspace(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        doc: &Document,
        frames: i64,
    ) {
        self.ux.panel_regions.clear();
        #[cfg(test)]
        self.ux.dock_tab_regions.clear();
        if let Some(name) = self.ux.maximized_panel.clone() {
            if self
                .panel_visibility()
                .iter()
                .any(|(_, n, v)| n == &name && *v)
            {
                let collapsed = self.ux.prefs.collapsed_panels.remove(&name);
                let rect = ui.available_rect_before_wrap();
                self.dock_stack(
                    ui,
                    ctx,
                    std::slice::from_ref(&name),
                    rect,
                    doc,
                    frames,
                    std::slice::from_ref(&name),
                    &mut Vec::new(),
                );
                if collapsed {
                    self.ux.prefs.collapsed_panels.insert(name);
                }
                return;
            }
            self.ux.maximized_panel = None;
        }
        let mut tree = self.ux.prefs.dock_tree.take().unwrap_or_default();
        self.shader_open |= tree.contains("Shaders") || self.ux.prefs.docks.contains_key("Shaders") || self.ux.prefs.floating.contains_key("Shaders");
        if !tree.contains("Render Queue") && !self.ux.prefs.docks.contains_key("Render Queue") {
            tree.insert("Timeline", "Render Queue".into(), 4);
        }
        if !tree.contains("Preview") && !self.ux.prefs.docks.contains_key("Preview") {
            tree.insert("Properties", "Preview".into(), 4);
        }
        if !tree.contains("History") && !self.ux.prefs.docks.contains_key("History") {
            tree.insert("Properties", "History".into(), 4);
        }
        if self.ux.prefs.alignment && !tree.contains("Alignment")
            && !self.ux.prefs.docks.contains_key("Alignment")
            && !self.ux.prefs.floating.contains_key("Alignment")
        {
            tree.insert("Properties", "Alignment".into(), 4);
        }
        // The initial default tree already contains Creative Assistant.
        // A saved custom layout without it is a deliberate absence; only
        // an explicit open action may add it back.
        if !tree.contains("Creative Assistant")
            && !self.ux.prefs.docks.contains_key("Creative Assistant")
            && !self.ux.prefs.floating.contains_key("Creative Assistant"){
            self.creative_assistant.open=false;
        }
        // Migrate layouts saved by versions that had a second, space-consuming
        // Node Canvas Viewer. Its preview now lives in the Composition panel.
        if tree.contains("Node Canvas Viewer") {
            tree = tree
                .remove("Node Canvas Viewer")
                .unwrap_or_else(|| Node::Stack(vec!["Composition".into()]));
        }
        self.ux.prefs.docks.remove("Node Canvas Viewer");
        self.ux.prefs.floating.remove("Node Canvas Viewer");
        self.ux.prefs.hidden_panels.remove("Node Canvas Viewer");
        self.ux.prefs.collapsed_panels.remove("Node Canvas Viewer");
        let visible: Vec<_> = self
            .panel_visibility()
            .into_iter()
            .filter(|(_, _, v)| *v)
            .map(|(_, name, _)| name)
            .collect();
        let mut targets = vec![];
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        self.dock_node(
            ui,
            ctx,
            ui.id().with(("dock-tree", self.workspace_generation)),
            &mut tree,
            rect,
            doc,
            frames,
            &visible,
            &mut targets,
        );
        for name in &visible {
            if tree.contains(name) {
                continue;
            }
            let bounds = self.ux.prefs.floating.get(name).copied().unwrap_or(
                if name == "Node Editor" || name == "Tracking" || name == "Chroma Key" {
                    [100., 100., 950., 640.]
                } else {
                    [100., 100., 400., 450.]
                },
            );
            let response = egui::Window::new(format!(
                "{} · Floating",
                if name == "Chroma Key" {
                    "Key Matte"
                } else {
                    name
                }
            ))
            .id(egui::Id::new(("detached", self.workspace_generation, name)))
            .default_pos([bounds[0], bounds[1]])
            .default_size([bounds[2], bounds[3]])
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(
                    ui.available_size().max(egui::vec2(240., 180.)),
                    egui::Sense::hover(),
                );
                self.dock_stack(
                    ui,
                    ctx,
                    std::slice::from_ref(name),
                    r,
                    doc,
                    frames,
                    &visible,
                    &mut targets,
                );
                ui.min_rect().size()
            });
            if let Some(response) = response {
                if let Some(size) = response.inner {
                    let pos = response.response.rect.min;
                    self.ux
                        .prefs
                        .floating
                        .insert(name.clone(), [pos.x, pos.y, size.x, size.y]);
                }
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.ux.dock_drag = None;
        }
        if let Some((name, start)) = self.ux.dock_drag.clone() {
            if let Some(pos) = ctx.pointer_hover_pos() {
                if pos.distance(start) > 5. {
                    let target = targets
                        .iter()
                        .rev()
                        .find(|(names, r): &&(Vec<String>, Rect)| {
                            r.shrink(4.).contains(pos)
                                && names.iter().any(|n| n != &name && tree.contains(n))
                        });
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("dock_preview"),
                    ));
                    if let Some((_, r)) = target {
                        painter.rect_filled(
                            drop_rect(*r, drop_edge(*r, pos)),
                            4.,
                            Color32::from_rgba_unmultiplied(140, 110, 230, 75),
                        );
                    }
                    painter.text(
                        pos + egui::vec2(16., 16.),
                        egui::Align2::LEFT_TOP,
                        format!("Move {name}"),
                        egui::FontId::proportional(12.),
                        Color32::WHITE,
                    );
                    if ctx.input(|i| i.pointer.primary_released()) {
                        let destination = target.map(|(names, r)| {
                            (
                                names.iter().find(|n| *n != &name).unwrap().clone(),
                                drop_edge(*r, pos),
                            )
                        });
                        tree = tree
                            .clone()
                            .remove(&name)
                            .unwrap_or_else(|| Node::Stack(vec![]));
                        if let Some((target, edge)) = destination {
                            tree.insert(&target, name.clone(), edge);
                            self.ux.prefs.docks.remove(&name);
                        } else {
                            self.ux.prefs.docks.insert(name.clone(), "floating".into());
                            self.ux
                                .prefs
                                .floating
                                .insert(name.clone(), [pos.x, pos.y, 400., 450.]);
                        }
                        self.ux.dock_drag = None;
                        ctx.request_repaint();
                    }
                } else if ctx.input(|i| i.pointer.primary_released()) {
                    self.ux.dock_drag = None;
                }
            }
        }
        self.ux.prefs.dock_tree = Some(tree);
    }
    #[allow(clippy::too_many_arguments)]
    fn dock_node(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        id: egui::Id,
        node: &mut Node,
        rect: Rect,
        doc: &Document,
        frames: i64,
        visible: &[String],
        targets: &mut Vec<(Vec<String>, Rect)>,
    ) {
        match node {
            Node::Stack(names) => {
                self.dock_stack(ui, ctx, names, rect, doc, frames, visible, targets)
            }
            Node::Split {
                vertical,
                ratio,
                a,
                b,
            } => {
                let shown = |n: &Node| visible.iter().any(|name| n.contains(name));
                let show_a = shown(a);
                let show_b = shown(b);
                if !show_a {
                    self.dock_node(
                        ui,
                        ctx,
                        id.with("b"),
                        b,
                        rect,
                        doc,
                        frames,
                        visible,
                        targets,
                    );
                    return;
                }
                if !show_b {
                    self.dock_node(
                        ui,
                        ctx,
                        id.with("a"),
                        a,
                        rect,
                        doc,
                        frames,
                        visible,
                        targets,
                    );
                    return;
                }
                *ratio = ratio.clamp(0.12, 0.88);
                let (ra, rb, handle) = if *vertical {
                    let y = rect.top() + rect.height() * *ratio;
                    (
                        Rect::from_min_max(rect.min, egui::pos2(rect.right(), y - 3.)),
                        Rect::from_min_max(egui::pos2(rect.left(), y + 3.), rect.max),
                        Rect::from_min_max(
                            egui::pos2(rect.left(), y - 3.),
                            egui::pos2(rect.right(), y + 3.),
                        ),
                    )
                } else {
                    let x = rect.left() + rect.width() * *ratio;
                    (
                        Rect::from_min_max(rect.min, egui::pos2(x - 3., rect.bottom())),
                        Rect::from_min_max(egui::pos2(x + 3., rect.top()), rect.max),
                        Rect::from_min_max(
                            egui::pos2(x - 3., rect.top()),
                            egui::pos2(x + 3., rect.bottom()),
                        ),
                    )
                };
                let response = ui
                    .interact(
                        handle,
                        // Split identity follows its tree path, not geometry:
                        // nested same-axis splits can share an origin, and
                        // resizing must keep the active divider's ID stable.
                        id.with("divider"),
                        egui::Sense::drag(),
                    )
                    .on_hover_cursor(if *vertical {
                        egui::CursorIcon::ResizeVertical
                    } else {
                        egui::CursorIcon::ResizeHorizontal
                    });
                if response.dragged() {
                    *ratio += if *vertical {
                        response.drag_delta().y / rect.height()
                    } else {
                        response.drag_delta().x / rect.width()
                    };
                }
                ui.painter()
                    .rect_filled(handle, 0., Color32::from_rgb(17, 19, 25));
                self.dock_node(ui, ctx, id.with("a"), a, ra, doc, frames, visible, targets);
                self.dock_node(ui, ctx, id.with("b"), b, rb, doc, frames, visible, targets);
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn dock_stack(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        names: &[String],
        rect: Rect,
        doc: &Document,
        _frames: i64,
        visible: &[String],
        targets: &mut Vec<(Vec<String>, Rect)>,
    ) {
        let names: Vec<_> = names
            .iter()
            .filter(|n| visible.contains(n))
            .cloned()
            .collect();
        if names.is_empty() {
            return;
        }
        if names.len() == 2
            && names.iter().any(|name| name == "Timeline")
            && names.iter().any(|name| name == "Render Queue")
        {
            targets.push((names.clone(), rect));
            let tab_key = "timeline-render-queue";
            let active = self
                .ux
                .dock_active_tabs
                .entry(tab_key.into())
                .or_insert_with(|| "Timeline".into());
            if !names.contains(active) {
                *active = if names.iter().any(|name| name == "Timeline") {
                    "Timeline".into()
                } else {
                    names[0].clone()
                };
            }
            let active = active.clone();
            let collapsed = self.ux.prefs.collapsed_panels.contains(&active);
            let header_rect = Rect::from_min_max(
                rect.min,
                egui::pos2(rect.right(), (rect.top() + 30.).min(rect.bottom())),
            );
            ui.painter()
                .rect_filled(header_rect, 2., Color32::from_rgb(25, 28, 35));
            let mut header = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("docked-tabs", tab_key))
                    .max_rect(header_rect.shrink(3.))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            header.set_clip_rect(header_rect.intersect(ui.clip_rect()));
            let mut close_active = false;
            header.horizontal(|ui| {
                if ui.small_button(if collapsed { "▸" } else { "▾" }).clicked() {
                    if collapsed {
                        self.ux.prefs.collapsed_panels.remove(&active);
                    } else {
                        self.ux.prefs.collapsed_panels.insert(active.clone());
                    }
                }
                close_active = ui.small_button("×").clicked();
                for name in ["Timeline", "Render Queue"] {
                    if names.iter().any(|visible| visible == name) {
                        let response = ui.add(
                            egui::Button::selectable(active == name, name)
                                .sense(egui::Sense::click_and_drag()),
                        );
                        #[cfg(test)]
                        self.ux.dock_tab_regions.insert(name.into(), response.rect);
                        if response.clicked() {
                            self.ux.dock_active_tabs.insert(tab_key.into(), name.into());
                            self.ux.selected_panel = name.into();
                        }
                        if response.drag_started() {
                            if let Some(pos) = response.interact_pointer_pos() {
                                self.ux.dock_drag =
                                    Some((name.into(), pos - response.drag_delta()));
                            }
                        }
                    }
                }
            });
            if close_active {
                self.ux.prefs.hidden_panels.insert(active.clone());
                if active == "Render Queue" {
                    self.alpha.queue_open = false;
                }
            }
            self.ux
                .panel_regions
                .insert(active.clone(), (rect, header.layer_id()));
            let body = Rect::from_min_max(egui::pos2(rect.left(), header_rect.bottom()), rect.max);
            if !collapsed && body.height() > 1. {
                ui.painter()
                    .rect_filled(body, 2., Color32::from_rgb(25, 28, 35));
                let mut content = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("docked-tab-body", &active))
                        .max_rect(body.shrink(3.))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                content.set_clip_rect(body.intersect(ui.clip_rect()));
                match active.as_str() {
                    "Timeline" => self.timeline_panel(&mut content, ctx, doc),
                    "Render Queue" => {
                        egui::ScrollArea::vertical()
                            .id_salt(("dock_scroll", "Render Queue"))
                            .show(&mut content, |ui| self.queue_contents(ui, ctx));
                    }
                    _ => (),
                }
            }
            if self.ux.selected_panel == active {
                header.painter().rect_stroke(
                    rect.shrink(1.),
                    2.,
                    egui::Stroke::new(1., Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
            }
            return;
        }
        targets.push((names.clone(), rect));
        let count = names
            .iter()
            .filter(|n| !self.ux.prefs.collapsed_panels.contains(*n))
            .count()
            .max(1);
        let gap = 2.;
        let height = ((rect.height()
            - names.len() as f32 * 30.
            - names.len().saturating_sub(1) as f32 * gap)
            / count as f32)
            .max(1.);
        let mut top = rect.top();
        for name in names {
            let collapsed = self.ux.prefs.collapsed_panels.contains(&name);
            let bottom = (top + 30. + if collapsed { 0. } else { height }).min(rect.bottom());
            let panel = Rect::from_min_max(
                egui::pos2(rect.left(), top),
                egui::pos2(rect.right(), bottom),
            );
            ui.painter()
                .rect_filled(panel, 2., Color32::from_rgb(25, 28, 35));
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("docked", &name))
                    .max_rect(panel.shrink(3.))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_clip_rect(panel.intersect(ui.clip_rect()));
            self.ux
                .panel_regions
                .insert(name.clone(), (panel, child.layer_id()));
            child.horizontal(|ui| {
                if ui.small_button(if collapsed { "▸" } else { "▾" }).clicked() {
                    if collapsed {
                        self.ux.prefs.collapsed_panels.remove(&name);
                    } else {
                        self.ux.prefs.collapsed_panels.insert(name.clone());
                        if name == "Chroma Key" {
                            self.chroma.clear_gpu_preview();
                            self.clear_chroma_preview_gpu();
                        }
                    }
                }
                if ui.small_button("×").clicked() {
                    self.ux.prefs.hidden_panels.insert(name.clone());
                    if name == "Render Queue" {
                        self.alpha.queue_open = false;
                    }
                    if name=="Scopes" {self.scopes.open=false;self.scopes.stop();}
                    if name == "Profiler" {
                        self.profiler.open = false;
                        self.profiler.stop();
                    }
                    if name == "Chroma Key" {
                        self.chroma.clear_gpu_preview();
                        self.clear_chroma_preview_gpu();
                    }
                }
                let header = ui.add_sized(
                    [ui.available_width().max(20.), 22.],
                    egui::Button::new("")
                        .left_text(if name == "Chroma Key" {
                            "Key Matte"
                        } else {
                            &name
                        })
                        .frame(false)
                        .sense(egui::Sense::click_and_drag()),
                );
                if header.clicked() {
                    if collapsed {
                        self.ux.prefs.collapsed_panels.remove(&name);
                    } else {
                        self.ux.prefs.collapsed_panels.insert(name.clone());
                    }
                }
                if header.drag_started() {
                    if let Some(pos) = header.interact_pointer_pos() {
                        self.ux.dock_drag = Some((name.clone(), pos - header.drag_delta()));
                    }
                }
                header
                    .on_hover_cursor(egui::CursorIcon::Grab)
                    .on_hover_text(
                    "Drag onto a panel edge to split; its center to stack; outside panels to float",
                );
            });
            if !collapsed {
                if self.composition_tab_suspended()
                    && matches!(name.as_str(),"Node Editor"|"Shaders"|"Tracking"|"Chroma Key"|"Preview"|"Font"|"Effects"|"Creative Assistant"|"Alignment")
                {
                    child.weak("Open a composition from Project to use this panel.");
                }else{
                match name.as_str() {
                    "Project" => self.project_contents(&mut child, doc),
                    "Creative Assistant" => self.creative_assistant_contents(&mut child),
                    "Timeline" => self.timeline_panel(&mut child, ctx, doc),
                    "Composition" => self.composition_contents(&mut child, ctx, doc),
                    "Item viewer" => self.item_viewer(&mut child, ctx),
                    "Node Editor" => self.node_editor(&mut child),
                    "Shaders" => self.shader_panel(&mut child),
                    "Tracking" => self.tracking_panel(&mut child, ctx),
                    "Chroma Key" => self.chroma_panel(&mut child, ctx),
                    "Preview" => self.preview_transport(&mut child),
                    _ => {
                        egui::ScrollArea::vertical()
                            .id_salt(("dock_scroll", &name))
                            .show(&mut child, |ui| match name.as_str() {
                                "Properties" => self.inspector_ui(ui),
                                "Alignment" => self.alignment_panel(ui),
                                "Font" => self.font_panel(ui),
                                "History" => self.history_panel(ui),
                                "Profiler" => self.profiler_panel(ui),
                                "Scopes" => self.scopes_panel(ui),
                                "Render Queue" => self.queue_contents(ui, ctx),
                                "Effects" => self.effects_controls(ui),
                                _ => (),
                            });
                    }
                }
                }
            }
            if self.ux.selected_panel == name {
                child.painter().rect_stroke(
                    panel.shrink(1.),
                    2.,
                    egui::Stroke::new(1., Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
            }
            top = bottom + gap;
        }
    }
}
impl Studio {
    pub(super) fn show_render_queue(&mut self) {
        self.alpha.queue_open = true;
        self.ux.prefs.hidden_panels.remove("Render Queue");
        self.ux
            .dock_active_tabs
            .insert("timeline-render-queue".into(), "Render Queue".into());
        self.ux.prefs.collapsed_panels.remove("Render Queue");
    }

    pub(super) fn ensure_creative_assistant_dock(&mut self){
        const NAME:&str="Creative Assistant";
        self.creative_assistant.open=true;
        self.ux.prefs.hidden_panels.remove(NAME);
        if self.ux.prefs.docks.contains_key(NAME)||self.ux.prefs.floating.contains_key(NAME){return;}
        let Some(tree)=self.ux.prefs.dock_tree.as_mut()else{return;};
        if tree.contains(NAME){return;}
        if tree.insert("Node Editor",NAME.into(),3)||tree.insert("Properties",NAME.into(),4){return;}
        self.dock_panel_edge(NAME,"right");
    }

    pub(super) fn dock_panel_edge(&mut self, name: &str, edge: &str) {
        let tree = self.ux.prefs.dock_tree.take().unwrap_or_default();
        let remaining = tree.remove(name).unwrap_or_else(|| Node::Stack(vec![]));
        if edge == "floating" {
            self.ux.prefs.dock_tree = Some(remaining);
            self.ux.prefs.docks.insert(name.into(), edge.into());
        } else {
            let added = Node::Stack(vec![name.into()]);
            let (a, b) = if edge == "left" {
                (added, remaining)
            } else {
                (remaining, added)
            };
            self.ux.prefs.dock_tree = Some(Node::Split {
                vertical: edge == "bottom",
                ratio: if edge == "left" { 0.25 } else { 0.75 },
                a: Box::new(a),
                b: Box::new(b),
            });
            self.ux.prefs.docks.remove(name);
        }
    }
}
#[cfg(test)]
mod tests {
    fn collect_text(shape: &egui::Shape, text: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => text.push(t.galley.text().to_owned()),
            egui::Shape::Vec(children) => {
                for child in children {
                    collect_text(child, text);
                }
            }
            _ => (),
        }
    }
    #[test]
    fn initial_assistant_dock_visible_but_saved_custom_absence_requires_explicit_open(){
        use super::*;
        let(tx,_)=mpsc::sync_channel(1);let(_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.ux.prefs=Default::default();
        assert!(s.creative_assistant.open);assert!(Node::default().contains("Creative Assistant"));
        let saved=Node::default().remove("Creative Assistant").unwrap();
        s.ux.prefs.dock_tree=Some(saved);
        let doc=s.session.document().clone();let ctx=egui::Context::default();
        let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,800.))),..Default::default()},|ui|s.docked_workspace(ui,&ctx,&doc,12));
        assert!(!s.creative_assistant.open);
        assert!(!s.ux.prefs.dock_tree.as_ref().unwrap().contains("Creative Assistant"));
        assert!(s.ux.prefs.dock_tree.as_ref().unwrap().contains("Composition"));
        s.ensure_creative_assistant_dock();assert!(s.creative_assistant.open);
        assert!(s.ux.prefs.dock_tree.as_ref().unwrap().contains("Creative Assistant"));
        assert!(s.ux.prefs.dock_tree.as_ref().unwrap().contains("Composition"));
        assert_eq!(s.session.document(),&doc);
    }
    #[test]
    fn nested_same_axis_dividers_do_not_emit_duplicate_widget_id_errors() {
        use super::*;
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.creative_assistant.open = true;
        s.authoring.nodes.open = true;
        s.ux.prefs = Default::default();
        let allowed = ["Properties", "Creative Assistant", "Node Editor"];
        for (_, name, _) in s.panel_visibility() {
            if !allowed.contains(&name.as_str()) {
                s.ux.prefs.hidden_panels.insert(name);
            }
        }
        s.ux.prefs.dock_tree = Some(Node::Split {
            vertical: false,
            ratio: 0.65,
            a: Box::new(Node::Split {
                vertical: false,
                ratio: 0.12,
                a: Box::new(Node::Stack(vec![
                    "Properties".into(),
                    "Preview".into(),
                    "History".into(),
                ])),
                b: Box::new(Node::Stack(vec!["Creative Assistant".into()])),
            }),
            b: Box::new(Node::Stack(vec!["Node Editor".into()])),
        });
        let ctx = egui::Context::default();
        ctx.options_mut(|options| options.warn_on_id_clash = true);
        // Initialize the existing workflow/Viewer through its normal UI before
        // capturing the document baseline, as in the user's already-open graph.
        let mut warm = ctx.run_ui(egui::RawInput::default(), |ui| s.node_editor(ui));
        warm.textures_delta.clear();
        let before = s.session.snapshot().document;
        let tree = serde_json::to_value(&s.ux.prefs.dock_tree).unwrap();
        for size in [egui::vec2(1424., 1332.), egui::vec2(1100., 800.)] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.snapshot().document;
                    s.docked_workspace(ui, &ctx, &doc, 96);
                },
            );
            output.textures_delta.clear();
            let mut text = vec![];
            for shape in &output.shapes {
                collect_text(&shape.shape, &mut text);
            }
            let errors: Vec<_> = text
                .iter()
                .filter(|t| t.contains("use of widget ID") || t.contains("Double use of"))
                .collect();
            assert!(errors.is_empty(), "Native egui ID diagnostics: {errors:?}");
            assert_eq!(s.session.snapshot().document, before);
            assert_eq!(serde_json::to_value(&s.ux.prefs.dock_tree).unwrap(), tree);
            for name in allowed {
                assert!(s.ux.panel_regions.contains_key(name), "Missing body {name}");
            }
        }
    }
    #[test]
    fn assistant_accepts_all_ordinary_stack_edges_and_invalid_insert_is_unchanged() {
        use super::*;
        for edge in 0..5 {
            let tree = Node::default();
            let mut tree = tree.remove("Creative Assistant").unwrap();
            assert!(tree.insert("Composition", "Creative Assistant".into(), edge));
            let value = serde_json::to_value(&tree).unwrap();
            let restored: Node = serde_json::from_value(value.clone()).unwrap();
            assert!(restored.contains("Composition") && restored.contains("Creative Assistant"));
            let mut restored = restored;
            assert!(!restored.insert("missing target", "Creative Assistant".into(), edge));
            assert_eq!(serde_json::to_value(&restored).unwrap(), value);
        }
    }
    #[test]
    fn tilde_maximize_restores_without_rewriting_workspace() {
        use super::*;
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.ux.prefs = Default::default();
        s.ux.hover_panel = "Timeline".into();
        s.ux.panel_regions.insert(
            "Timeline".into(),
            (Rect::EVERYTHING, egui::LayerId::background()),
        );
        let prefs = serde_json::to_value(&s.ux.prefs).unwrap();
        let before = s.session.snapshot();
        let ctx = egui::Context::default();
        for expected in [Some("Timeline"), None] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::Backtick,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    }],
                    ..Default::default()
                },
                |_| s.app_shortcuts(&ctx),
            );
            output.textures_delta.clear();
            assert_eq!(s.ux.maximized_panel.as_deref(), expected);
            assert_eq!(serde_json::to_value(&s.ux.prefs).unwrap(), prefs);
            assert_eq!(s.session.snapshot().document, before.document);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::Backtick,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers: Default::default(),
                    }],
                    ..Default::default()
                },
                |_| {},
            );
            output.textures_delta.clear();
        }
    }

    use super::*;
    #[test]
    fn render_queue_participates_in_docking_and_survives_float_round_trip() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.ux.prefs = Default::default();
        s.alpha.queue_open = true;
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1500., 1000.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.snapshot().document;
                    s.docked_workspace(ui, &ctx, &doc, 96);
                },
            );
            out.textures_delta.clear();
        };
        run(&mut s, vec![]);
        run(&mut s, vec![]);
        assert_eq!(
            s.ux.dock_active_tabs
                .get("timeline-render-queue")
                .map(String::as_str),
            Some("Timeline")
        );
        let timeline_rect = s.ux.panel_regions["Timeline"].0;
        assert!(!s.ux.panel_regions.contains_key("Render Queue"));
        let queue_tab = s.ux.dock_tab_regions["Render Queue"];
        let tab_click = |pos: egui::Pos2, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(queue_tab.center()),
                tab_click(queue_tab.center(), true),
            ],
        );
        run(&mut s, vec![tab_click(queue_tab.center(), false)]);
        run(&mut s, vec![]);
        assert_eq!(
            s.ux.dock_active_tabs
                .get("timeline-render-queue")
                .map(String::as_str),
            Some("Render Queue")
        );
        assert!(!s.ux.panel_regions.contains_key("Timeline"));
        assert_eq!(s.ux.panel_regions["Render Queue"].0, timeline_rect);
        let timeline_tab = s.ux.dock_tab_regions["Timeline"];
        run(
            &mut s,
            vec![
                egui::Event::PointerMoved(timeline_tab.center()),
                tab_click(timeline_tab.center(), true),
            ],
        );
        run(&mut s, vec![tab_click(timeline_tab.center(), false)]);
        run(&mut s, vec![]);
        assert!(s.ux.panel_regions.contains_key("Timeline"));
        assert!(!s.ux.panel_regions.contains_key("Render Queue"));
        assert!(s
            .ux
            .prefs
            .dock_tree
            .as_ref()
            .unwrap()
            .contains("Render Queue"));
        s.dock_panel_edge("Render Queue", "floating");
        run(&mut s, vec![]);
        assert!(!s
            .ux
            .prefs
            .dock_tree
            .as_ref()
            .unwrap()
            .contains("Render Queue"));
        assert!(s.ux.panel_regions.contains_key("Render Queue"));
        s.dock_panel_edge("Render Queue", "right");
        run(&mut s, vec![]);
        assert!(s
            .ux
            .prefs
            .dock_tree
            .as_ref()
            .unwrap()
            .contains("Render Queue"));
    }
    #[test]
    fn clicking_docked_heading_collapses_and_restores_stack_space() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.ux.prefs = Default::default();
        s.ux.prefs.dock_tree = Some(Node::Stack(vec!["Properties".into(), "Font".into()]));
        s.ux.prefs.font = true;
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(700., 650.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let d = s.session.snapshot().document;
                    s.docked_workspace(ui, &ctx, &d, 96);
                },
            );
            out.textures_delta.clear();
        };
        run(&mut s, vec![]);
        run(&mut s, vec![]);
        let r = s.ux.panel_regions["Properties"].0;
        let p = egui::pos2(r.left() + 12., r.top() + 15.);
        let button = |pressed| egui::Event::PointerButton {
            pos: p,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        run(&mut s, vec![egui::Event::PointerMoved(p), button(true)]);
        run(&mut s, vec![button(false)]);
        run(&mut s, vec![]);
        assert!(s.ux.prefs.collapsed_panels.contains("Properties"));
        assert!(s.ux.panel_regions["Properties"].0.height() <= 30.);
        run(&mut s, vec![button(true)]);
        run(&mut s, vec![button(false)]);
        assert!(!s.ux.prefs.collapsed_panels.contains("Properties"));
    }
    #[test]
    fn move_split_stack_float_and_restore_preserves_unique_panels() {
        let tree = Node::Stack(vec![
            "Composition".into(),
            "Node Canvas Viewer".into(),
            "Timeline".into(),
        ])
        .remove("Node Canvas Viewer")
        .unwrap();
        assert!(tree.contains("Composition"));
        assert!(tree.contains("Timeline"));
        assert!(!tree.contains("Node Canvas Viewer"));
        let mut tree = Node::default().remove("Font").unwrap();
        assert!(tree.insert("Project", "Font".into(), 3));
        let mut tree = tree.remove("Effects").unwrap();
        assert!(tree.insert("Font", "Effects".into(), 4));
        let saved = serde_json::to_string(&tree).unwrap();
        let tree: Node = serde_json::from_str(&saved).unwrap();
        let tree = tree.remove("Composition").unwrap();
        assert!(!tree.contains("Composition"));
        for name in [
            "Project",
            "Font",
            "Effects",
            "Properties",
            "Timeline",
            "Item viewer",
        ] {
            assert!(tree.contains(name));
        }
        assert!(Node::Stack(vec!["Font".into()]).remove("Font").is_none());
    }
    #[test]
    fn real_workspace_panels_have_disjoint_bounds_and_modes_clear_time_lane() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.ux.prefs = Default::default();
        s.ux.show_modes = true;
        s.sync_fields();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1500., 950.),
                )),
                ..Default::default()
            },
            |ui| {
                let d = s.session.snapshot().document;
                let frames = editor::timeline_frames(&d).unwrap();
                s.docked_workspace(ui, &ctx, &d, frames);
            },
        );
        out.textures_delta.clear();
        let panels = &s.ux.panel_regions;
        for (a, (ra, _)) in panels {
            for (b, (rb, _)) in panels {
                if a != b {
                    assert!(!ra.intersects(*rb), "{a} overlaps {b}");
                }
            }
        }
        assert!(panels.contains_key("Project"));
        assert!(panels.contains_key("Composition"));
        assert!(!panels.contains_key("Node Canvas Viewer"));
        assert!(s.ux.timeline_ruler.unwrap().left() >= panels["Timeline"].0.left() + 340.);
        assert_eq!(
            drop_edge(panels["Project"].0, panels["Project"].0.center()),
            4
        );
        out.textures_delta.clear();
    }
}
