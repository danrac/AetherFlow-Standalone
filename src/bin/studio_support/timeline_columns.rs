use super::*;
pub fn defaults() -> [f32; 5] {
    [170., 180., 125., 95., 220.]
}
pub(super) fn cell<R>(ui: &mut egui::Ui, width: f32, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let (r, _) = ui.allocate_exact_size(egui::vec2(width, ROW_HEIGHT), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("column", r.left().to_bits(), r.top().to_bits()))
            .max_rect(r.shrink2(egui::vec2(2., 0.)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    ui.painter().vline(
        r.right(),
        r.y_range(),
        egui::Stroke::new(1., Color32::from_rgb(48, 55, 67)),
    );
    child.spacing_mut().item_spacing.x = 3.;
    body(&mut child)
}
pub(super) const ROW_HEIGHT: f32 = 22.;

#[derive(Clone, Copy)]
pub(super) struct Columns {
    pub av: f32,
    pub layer: f32,
    pub switches: f32,
    pub mode: f32,
    pub matte: f32,
    pub parent: f32,
}

impl Columns {
    pub(super) fn fitting(
        width: f32,
        preferred: [f32; 5],
        switches: f32,
        show_modes: bool,
    ) -> Self {
        let av = 44.;
        let switches = switches.clamp(44., 70.);
        let room = (width - av - switches).max(0.);
        let [mode, matte, parent] = if show_modes {
            let available = (room - 120.).max(0.);
            let requested = [preferred[3], preferred[4], preferred[2]].map(|width| width.max(24.));
            let scale = (available / requested.iter().sum::<f32>()).min(1.);
            requested.map(|width| (width * scale).floor())
        } else {
            [0.; 3]
        };
        Self {
            av,
            layer: (room - mode - matte - parent).max(1.),
            switches,
            mode,
            matte,
            parent,
        }
    }
}

fn header_band(ui: &egui::Ui, rect: Rect, title: &str) {
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(11.),
        Color32::from_rgb(174, 185, 201),
    );
}

pub(super) fn switch(
    ui: &mut egui::Ui,
    icon: icons::Icon,
    active: bool,
    tip: &str,
) -> egui::Response {
    let response = ui.add_sized(
        [17., ROW_HEIGHT],
        egui::Button::new("").frame_when_inactive(false),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), active, tip)
    });
    icons::paint(
        ui,
        response.rect,
        icon,
        if !ui.is_enabled() || !active {
            Color32::from_rgb(113, 124, 141)
        } else {
            Color32::from_rgb(191, 217, 239)
        },
    );
    response.on_hover_text(tip)
}

fn header_icon(ui: &mut egui::Ui, icon: icons::Icon, tip: &str) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(17., ROW_HEIGHT), egui::Sense::hover());
    icons::paint(ui, rect, icon, Color32::from_rgb(164, 178, 197));
    response.on_hover_text(tip);
}

pub(super) fn source_icon(doc: &Document, layer: &Layer) -> icons::Icon {
    use icons::Icon;
    if layer.camera.is_some() {
        return Icon::Camera;
    }
    if layer.light.is_some() {
        return Icon::Cube;
    }
    let source = layer.source.as_deref();
    if let Some(id) = source {
        if aetherflow_headless::text::source(doc, id).is_some() {
            return Icon::Text;
        }
        if doc.compositions.iter().any(|c| c.id == id) {
            return Icon::Composition;
        }
    }
    let kind = source
        .and_then(|id| doc.assets.iter().find(|asset| asset.id == id))
        .map_or(layer.kind.as_str(), |asset| asset.kind.as_str());
    match kind {
        "video" => Icon::Video,
        "audio" => Icon::Audio,
        "image" => Icon::Image,
        "vector" => Icon::Vector,
        "text" => Icon::Text,
        "shape" | "path" => Icon::Ellipse,
        "mesh" => Icon::Cube,
        "null" | "adjustment" => Icon::Null,
        _ => Icon::Solid,
    }
}

impl Studio {
    pub(super) fn timeline_column_headers(&mut self, ui: &mut egui::Ui, columns: Columns) {
        let min = ui.cursor().min;
        let background = Rect::from_min_size(min, egui::vec2(ui.available_width(), ROW_HEIGHT));
        ui.painter()
            .rect_filled(background, 0., Color32::from_rgb(40, 46, 57));
        ui.spacing_mut().item_spacing.x = 0.;
        cell(ui, columns.av, |ui| {
            for (icon, tip) in [
                (icons::Icon::Eye, "Visibility"),
                (icons::Icon::Solo, "Solo"),
            ] {
                header_icon(ui, icon, tip);
            }
        });
        cell(ui, columns.layer, |ui| {
            header_band(ui, ui.max_rect(), "Layer Name")
        });
        cell(ui, columns.switches, |ui| {
            header_icon(ui, icons::Icon::MotionBlur, "Motion Blur");
            header_icon(ui, icons::Icon::Cube, "3D Layer");
        });
        for (index, width, title) in [
            (3, columns.mode, "Mode"),
            (4, columns.matte, "Track Matte"),
            (2, columns.parent, "Parent & Link"),
        ] {
            if width < 24. {
                if width > 0. {
                    cell(ui, width, |_| {});
                }
                continue;
            }
            let edge = ui.cursor().left() + width;
            cell(ui, width, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(title).small()).truncate())
                    .on_hover_text(title);
            });
            let grip = Rect::from_min_max(
                egui::pos2(edge - 3., min.y),
                egui::pos2(edge + 3., min.y + ROW_HEIGHT),
            );
            let resize = ui
                .interact(
                    grip.intersect(ui.clip_rect()),
                    ui.id().with(("resize-column", index)),
                    egui::Sense::drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if resize.dragged() {
                self.ux.prefs.timeline_columns[index] = (self.ux.prefs.timeline_columns[index]
                    + ui.input(|i| i.pointer.delta().x))
                .clamp(24., 1200.);
            }
        }
        ui.painter().hline(
            background.x_range(),
            background.bottom(),
            egui::Stroke::new(1., Color32::from_rgb(62, 70, 84)),
        );
    }
    pub(super) fn toggle_layer_motion_blur(&mut self, id: &str) {
        let mut doc = self.session.snapshot().document;
        let c = doc.composition_mut();
        let Some(layer) = c.layers.iter_mut().find(|l| l.id == id) else {
            return;
        };
        layer.motion_blur = !layer.motion_blur;
        // Arming a layer makes the feature visible immediately; the master remains
        // available as an explicit preview override thereafter.
        if layer.motion_blur {
            c.motion_blur.enabled = true;
        }
        editor::feature(&mut doc, "motion-blur.v1");
        self.replace_project(doc);
    }
    pub(super) fn timeline_toggle_cells(&mut self, ui: &mut egui::Ui, layer: &Layer, width: f32) {
        cell(ui, width, |ui| {
            if switch(
                ui,
                icons::Icon::MotionBlur,
                layer.motion_blur,
                if layer.motion_blur {
                    "Disable motion blur for this layer"
                } else {
                    "Enable motion blur for this layer"
                },
            )
            .clicked()
            {
                self.toggle_layer_motion_blur(&layer.id);
            }
            self.timeline_3d_switch(ui, layer);
        });
    }
    pub(super) fn timeline_3d_switch(&mut self, ui: &mut egui::Ui, layer: &Layer) {
        let allowed = layer.kind != "adjustment"
            && layer.camera.is_none()
            && !workspace::is_audio(self.session.document(), layer);
        if ui
            .add_enabled_ui(allowed, |ui| {
                switch(
                    ui,
                    icons::Icon::Cube,
                    layer.scene_3d,
                    "Toggle 3D · text becomes live extruded text",
                )
            })
            .inner
            .clicked()
        {
            if !self.selected_ids().contains(&layer.id) {
                self.select_layer(&layer.id);
            }
            self.set_layers_3d(!layer.scene_3d);
        }
    }
    pub(super) fn timeline_mode_cells(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        columns: Columns,
    ) {
        use aetherflow_headless::document::{TrackMatte, BLEND_MODES, MATTE_MODES};
        let doc = self.session.snapshot().document;
        let parent = parenting::link(&doc, &layer.id).and_then(|l| l.parent);
        let mut next_parent = parent.clone();
        if next_parent != parent {
            match parenting::assign(&doc, &layer.id, next_parent.as_deref(), self.time()) {
                Ok(d) => self.replace_project(d),
                Err(e) => self.status = e.to_string(),
            }
        }
        let mut blend = layer.blend.clone();
        cell(ui, columns.mode, |ui| {
            if columns.mode < 24. {
                return;
            }
            egui::ComboBox::from_id_salt(("mode-cell", &layer.id))
                .width((columns.mode - 8.).max(16.))
                .truncate()
                .selected_text(&blend)
                .show_ui(ui, |ui| {
                    for m in BLEND_MODES {
                        ui.selectable_value(&mut blend, m.into(), m);
                    }
                });
        });
        let mut source = layer.matte.as_ref().map(|m| m.layer.clone());
        let mut mode = layer
            .matte
            .as_ref()
            .map_or("alpha".into(), |m| m.mode.clone());
        cell(ui, columns.matte, |ui| {
            if columns.matte < 24. {
                return;
            }
            egui::ComboBox::from_id_salt(("matte-cell", &layer.id))
                .width(if source.is_some() && columns.matte >= 68. {
                    (columns.matte * 0.55 - 10.).max(12.)
                } else {
                    (columns.matte - 8.).max(12.)
                })
                .truncate()
                .selected_text(
                    source
                        .as_ref()
                        .and_then(|id| doc.composition().layers.iter().find(|l| &l.id == id))
                        .map_or("None", |l| l.name.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut source, None, "None");
                    for l in &doc.composition().layers {
                        if l.id != layer.id {
                            ui.selectable_value(&mut source, Some(l.id.clone()), &l.name);
                        }
                    }
                });
            if source.is_some() && columns.matte >= 68. {
                egui::ComboBox::from_id_salt(("matte-type-cell", &layer.id))
                    .width((columns.matte * 0.45 - 6.).max(16.))
                    .truncate()
                    .selected_text(&mode)
                    .show_ui(ui, |ui| {
                        for m in MATTE_MODES {
                            ui.selectable_value(&mut mode, m.into(), m);
                        }
                    });
            }
        });
        cell(ui, columns.parent, |ui| {
            if columns.parent < 24. {
                return;
            }
            ui.add_enabled_ui(!layer.scene_3d, |ui| {
                egui::ComboBox::from_id_salt(("parent-cell", &layer.id))
                    .width((columns.parent - 8.).max(16.))
                    .truncate()
                    .selected_text(
                        parent
                            .as_ref()
                            .and_then(|id| doc.composition().layers.iter().find(|l| &l.id == id))
                            .map_or("None", |l| l.name.as_str()),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut next_parent, None, "None");
                        for l in &doc.composition().layers {
                            if l.id != layer.id && !l.scene_3d {
                                ui.selectable_value(&mut next_parent, Some(l.id.clone()), &l.name);
                            }
                        }
                    })
            });
        });
        let matte = source.map(|layer| TrackMatte { layer, mode });
        if blend != layer.blend || matte != layer.matte {
            let mut next = self.session.snapshot().document;
            if let Some(m) = &matte {
                if layer.matte.as_ref().is_none_or(|old| old.layer != m.layer) {
                    if let Some(source) = next
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == m.layer)
                    {
                        source.visible = false;
                    }
                }
            }
            let target = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == layer.id)
                .unwrap();
            target.blend = blend;
            target.matte = matte;
            editor::feature(&mut next, "blend-mattes.v1");
            self.replace_project(next);
        }
    }
}

#[cfg(test)]
#[test]
fn columns_keep_room_for_layer_names_and_fit_the_timeline_divider() {
    for width in [340., 640., 900.] {
        let compact = Columns::fitting(width, defaults(), 60., false);
        let expanded = Columns::fitting(width, defaults(), 60., true);
        assert!(expanded.layer >= 120.);
        assert_eq!(compact.mode + compact.matte + compact.parent, 0.);
        assert!(expanded.mode > 0. && expanded.matte > 0. && expanded.parent > 0.);
        for row in [compact, expanded] {
            assert_eq!(
                row.av + row.layer + row.switches + row.mode + row.matte + row.parent,
                width
            );
        }
    }
}

#[cfg(test)]
mod camera_icon_tests {
    use super::*;

    #[test]
    fn timeline_camera_has_its_own_source_icon() {
        let (doc, id) = aetherflow_headless::scene3d::create_camera(&editor::demo()).unwrap();
        let camera = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        assert!(matches!(source_icon(&doc, camera), icons::Icon::Camera));
    }
}
