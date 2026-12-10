//! Gesture drafts commit once at pointer release; revision-keyed and disposable.
use crate::icons;
use aetherflow_headless::{
    document::{Document, Layer},
    session::Command,
    text3d::{self, Extrusion},
};
use eframe::egui;
use std::collections::BTreeMap;
#[derive(Clone)]
struct Draft {
    value: Extrusion,
    materials: BTreeMap<String, text3d::materials::Material>,
}
pub fn show(
    ui: &mut egui::Ui,
    doc: &Document,
    layer: &Layer,
    revision: u64,
    session_id: u64,
) -> Vec<Command> {
    let Some(value) = &layer.extrusion else {
        return vec![];
    };
    let key = ui
        .id()
        .with((&layer.id, revision, session_id, "text-geometry-draft"));
    let cancelled = key.with("cancelled");
    if ui
        .data_mut(|d| d.get_temp::<bool>(cancelled))
        .unwrap_or(false)
    {
        if ui.input(|i| i.pointer.any_down()) {
            ui.small("Edit cancelled");
            return vec![];
        }
        ui.data_mut(|d| d.remove::<bool>(cancelled));
    }
    let original = text3d::materials::list(doc);
    let mut draft = ui
        .data_mut(|d| d.get_temp::<Draft>(key))
        .unwrap_or_else(|| Draft {
            value: value.clone(),
            materials: original.clone(),
        });
    icons::property_row(ui, "Extrusion · px", |ui| {
        ui.add(
            icons::Number::new(&mut draft.value.depth)
                .range(0.1..=1000.)
                .speed(0.5),
        );
    });
    let mut enabled = draft.value.bevel.is_some();
    if ui.checkbox(&mut enabled, "Bevel").changed() {
        draft.value.bevel = enabled.then(|| text3d::Bevel {
            depth: 1f64.min(draft.value.depth * 0.5),
            ..Default::default()
        });
    }
    if let Some(b) = &mut draft.value.bevel {
        b.depth = b.depth.min(draft.value.depth * 0.5);
        icons::property_row(ui, "Width · px", |ui| {
            ui.add(
                icons::Number::new(&mut b.width)
                    .range(0.01..=100.)
                    .speed(0.05),
            );
        });
        icons::property_row(ui, "Bevel depth · px", |ui| {
            ui.add(
                icons::Number::new(&mut b.depth)
                    .range(0.01..=draft.value.depth * 0.5)
                    .speed(0.05),
            );
        });
        icons::property_row(ui, "Segments", |ui| {
            ui.add(icons::Number::new(&mut b.segments).range(1..=16));
        });
        ui.horizontal(|ui| {
            if ui.small_button("Straight").clicked() {
                b.controls = [[1. / 3.; 2], [2. / 3.; 2]];
            }
            if ui.small_button("Round").clicked() {
                b.controls = [[0., 0.55228475], [0.44771525, 1.]];
            }
        });
        profile(ui, b);
        ui.small("Drag the profile handles · geometry updates on release");
    }
    icons::property_row(ui, "Default side color", |ui| {
        icons::color_picker(ui, &mut draft.value.side_color);
    });
    ui.collapsing("Face materials", |ui| {
        for (i, label) in ["Front", "Back", "Sides", "Bevel"].iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.label(*label);
                    let label = draft.value.materials[i]
                        .as_ref()
                        .and_then(|id| draft.materials.get(id))
                        .map_or("Inherit", |m| m.name.as_str());
                    egui::ComboBox::from_id_salt("material")
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut draft.value.materials[i], None, "Inherit");
                            for (id, m) in &draft.materials {
                                ui.selectable_value(
                                    &mut draft.value.materials[i],
                                    Some(id.clone()),
                                    &m.name,
                                );
                            }
                        });
                    if ui
                        .small_button("+")
                        .on_hover_text("Create a shared text material")
                        .clicked()
                        && draft.materials.len() < 64
                    {
                        let id = (1..)
                            .map(|n| format!("text-material-{n}"))
                            .find(|id| !draft.materials.contains_key(id))
                            .unwrap();
                        let surface = text3d::surfaces(doc, layer).0[i].clone();
                        draft.materials.insert(
                            id.clone(),
                            text3d::materials::Material {
                                name: format!("{} {}", layer.name, label_for(i)),
                                surface,
                            },
                        );
                        draft.value.materials[i] = Some(id);
                    }
                });
                if let Some(m) = draft.value.materials[i]
                    .as_ref()
                    .and_then(|id| draft.materials.get_mut(id))
                {
                    ui.collapsing("Material settings", |ui| {
                        ui.text_edit_singleline(&mut m.name);
                        icons::material_model(ui, &mut m.surface);
                        icons::property_row(ui, "Color", |ui| {
                            icons::color_picker(ui, &mut m.surface.color);
                        });
                        for (label, v, max) in [
                            ("Roughness", &mut m.surface.roughness, 1.),
                            ("Specular", &mut m.surface.specular, 1.),
                            ("Emission", &mut m.surface.emission, 100.),
                        ] {
                            if label == "Specular"
                                && m.surface.model
                                    == aetherflow_headless::lighting::Model::MetallicRoughness
                            {
                                continue;
                            }
                            icons::property_row(ui, label, |ui| {
                                ui.add(icons::Number::new(v).range(0. ..=max).speed(0.01));
                            });
                        }
                        ui.small("Shared by every text region using this material");
                    });
                }
            });
        }
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| {
            d.remove::<Draft>(key);
            d.insert_temp(cancelled, true);
        });
        return vec![];
    }
    if ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.insert_temp(key, draft));
        return vec![];
    }
    ui.data_mut(|d| d.remove::<Draft>(key));
    let mut commands = vec![];
    for (id, m) in &draft.materials {
        if original.get(id) != Some(m) {
            commands.push(Command::TextMaterial {
                id: id.clone(),
                value: Some(m.clone()),
            });
        }
    }
    if &draft.value != value {
        commands.push(Command::TextExtrusion {
            layer: layer.id.clone(),
            value: Some(draft.value),
        });
    }
    commands
}
fn label_for(i: usize) -> &'static str {
    ["Front", "Back", "Sides", "Bevel"][i]
}
fn profile(ui: &mut egui::Ui, b: &mut text3d::Bevel) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().min(250.), 130.),
        egui::Sense::drag(),
    );
    let plot = rect.shrink(10.);
    let screen = |p: [f64; 2]| {
        egui::pos2(
            plot.left() + p[0] as f32 * plot.width(),
            plot.bottom() - p[1] as f32 * plot.height(),
        )
    };
    let id = response.id.with("handle");
    if response.drag_started() {
        if let Some(p) = response.interact_pointer_pos() {
            let h = (0..2)
                .min_by(|a, c| {
                    screen(b.controls[*a])
                        .distance(p)
                        .total_cmp(&screen(b.controls[*c]).distance(p))
                })
                .unwrap();
            if screen(b.controls[h]).distance(p) < 16. {
                ui.data_mut(|d| d.insert_temp(id, h));
            }
        }
    }
    if response.dragged() {
        if let (Some(h), Some(p)) = (
            ui.data_mut(|d| d.get_temp::<usize>(id)),
            response.interact_pointer_pos(),
        ) {
            let q = [
                ((p.x - plot.left()) / plot.width()) as f64,
                ((plot.bottom() - p.y) / plot.height()) as f64,
            ];
            for (i, v) in q.into_iter().enumerate() {
                b.controls[h][i] = if h == 0 {
                    v.clamp(0., b.controls[1][i])
                } else {
                    v.clamp(b.controls[0][i], 1.)
                };
            }
        }
    }
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<usize>(id));
    }
    let painter = ui.painter_at(rect);
    let gray = egui::Color32::from_gray(70);
    painter.rect_filled(rect, 3., egui::Color32::from_gray(22));
    for t in [0., 0.25, 0.5, 0.75, 1.] {
        painter.line_segment(
            [screen([t, 0.]), screen([t, 1.])],
            egui::Stroke::new(0.5, gray),
        );
        painter.line_segment(
            [screen([0., t]), screen([1., t])],
            egui::Stroke::new(0.5, gray),
        );
    }
    painter.add(egui::Shape::line(
        (0..=32).map(|i| screen(b.sample(i as f64 / 32.))).collect(),
        egui::Stroke::new(2., egui::Color32::LIGHT_BLUE),
    ));
    for (i, p) in b.controls.iter().enumerate() {
        painter.line_segment(
            [screen([i as f64; 2]), screen(*p)],
            egui::Stroke::new(1., gray),
        );
        painter.circle_filled(screen(*p), 5., egui::Color32::LIGHT_BLUE);
    }
    response.on_hover_text("Bevel cross-section: horizontal = depth, vertical = outward width. Drag either blue handle.");
}
