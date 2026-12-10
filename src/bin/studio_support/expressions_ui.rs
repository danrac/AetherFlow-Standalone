use super::*;
use aetherflow_headless::expressions::{self, Expression};
#[derive(Clone)]
struct InlineDraft {
    revision: u64,
    source: String,
    error: Option<String>,
}
impl Studio {
    pub(super) fn apply_inline_expression_submission(
        &mut self,
        ui: &egui::Ui,
        field_id: egui::Id,
        layer: &Layer,
        property: &str,
    ) {
        let Some(source) = icons::take_expression_submission(ui, field_id) else {
            return;
        };
        self.apply(vec![Command::Expression {
            layer: layer.id.clone(),
            property: property.to_owned(),
            value: (!source.is_empty()).then_some(Expression {
                version: 1,
                enabled: true,
                source,
            }),
        }]);
    }

    pub(super) fn inline_expressions(&mut self, ui: &mut egui::Ui, layer: &Layer, property: &str) {
        let channels: &[&str] = match property {
            "position" => &["positionX", "positionY"],
            "scale" => &["scaleX", "scaleY"],
            p if expressions::PROPERTIES.contains(&p) => std::slice::from_ref(&property),
            _ => return,
        };
        for &channel in channels {
            // Numeric fields already accept inline expressions. Keep the
            // secondary formula row out of the way unless a formula exists.
            let Some(authored) = layer.expressions.get(channel) else {
                continue;
            };
            ui.push_id((&layer.id, channel, "inline-expression"), |ui| {
                let snap = self.session.snapshot();
                let id = ui.id().with((snap.session_id, "draft"));
                let mut draft = ui
                    .ctx()
                    .data_mut(|data| data.get_temp::<InlineDraft>(id))
                    .filter(|draft| draft.revision == snap.revision)
                    .unwrap_or_else(|| InlineDraft {
                        revision: snap.revision,
                        source: authored.source.clone(),
                        error: None,
                    });
                ui.horizontal(|ui| {
                    let enabled = authored.enabled;
                    if ui
                        .selectable_label(enabled, "ƒx")
                        .on_hover_text(format!(
                            "Enable / bypass {channel} expression; preserves keyframes"
                        ))
                        .clicked()
                    {
                        self.apply(vec![Command::Expression {
                            layer: layer.id.clone(),
                            property: channel.into(),
                            value: Some(Expression {
                                version: 1,
                                enabled: !enabled,
                                source: authored.source.clone(),
                            }),
                        }]);
                    }
                    ui.small(match channel {
                        "positionX" => "Position X",
                        "positionY" => "Position Y",
                        "scaleX" => "Scale X",
                        "scaleY" => "Scale Y",
                        "rotation" => "Rotation",
                        "opacity" => "Opacity",
                        _ => channel,
                    });
                    {
                        let field_id = ui.id().with("formula");
                        let was_focused = ui.memory(|memory| memory.has_focus(field_id));
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut draft.source)
                                .id(field_id)
                                .font(egui::TextStyle::Monospace)
                                .desired_width((ui.available_width() - 45.).max(50.)),
                        );
                        if response.changed() {
                            draft.error = None;
                        }
                        let enter = (was_focused || response.has_focus() || response.lost_focus())
                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui
                            .small_button("✓")
                            .on_hover_text("Apply expression (Enter)")
                            .clicked()
                            || enter
                        {
                            self.apply(vec![Command::Expression {
                                layer: layer.id.clone(),
                                property: channel.into(),
                                value: Some(Expression {
                                    version: 1,
                                    enabled,
                                    source: draft.source.clone(),
                                }),
                            }]);
                            let accepted = self
                                .session
                                .snapshot()
                                .document
                                .composition()
                                .layers
                                .iter()
                                .find(|current| current.id == layer.id)
                                .and_then(|current| current.expressions.get(channel))
                                .is_some_and(|expression| {
                                    expression.source == draft.source
                                        && expression.enabled == enabled
                                });
                            draft.error = (!accepted).then(|| self.status.clone());
                        }
                        if ui
                            .small_button("×")
                            .on_hover_text("Remove expression; retain keyframes")
                            .clicked()
                        {
                            self.apply(vec![Command::Expression {
                                layer: layer.id.clone(),
                                property: channel.into(),
                                value: None,
                            }]);
                        }
                        if (was_focused || response.has_focus() || response.lost_focus())
                            && ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            draft.source = authored.source.clone();
                            draft.error = None;
                            response.surrender_focus();
                        }
                    }
                });
                if let Some(error) = &draft.error {
                    ui.colored_label(Color32::YELLOW, format!("Not applied: {error}"));
                }
                if let Err(error) = expressions::diagnostic(layer, channel, self.time()) {
                    ui.colored_label(Color32::YELLOW, error.message);
                }
                ui.ctx().data_mut(|data| data.insert_temp(id, draft));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_expression_toggle_edit_bypass_and_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let ctx = egui::Context::default();
        let initial = s.session.snapshot().document;
        s.selected = initial.composition().layers[0].id.clone();
        s.apply(vec![Command::Expression {
            layer: s.selected.clone(),
            property: "positionX".into(),
            value: Some(Expression {
                version: 1,
                enabled: false,
                source: "value".into(),
            }),
        }]);
        let before = s.session.snapshot().document;
        fn draw(
            s: &mut Studio,
            ctx: &egui::Context,
            events: Vec<egui::Event>,
        ) -> Vec<(String, egui::Pos2)> {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let layer = s.layer().unwrap();
                    s.inline_expressions(ui, &layer, "positionX");
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape {
                        Some((t.galley.text().into(), t.pos + egui::vec2(3., 3.)))
                    } else {
                        None
                    }
                })
                .collect()
        }
        fn click(s: &mut Studio, ctx: &egui::Context, p: egui::Pos2) {
            for pressed in [true, false] {
                draw(
                    s,
                    ctx,
                    vec![
                        egui::Event::PointerMoved(p),
                        egui::Event::PointerButton {
                            pos: p,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
        }
        let shapes = draw(&mut s, &ctx, vec![]);
        assert_eq!(s.session.snapshot().document, before);
        let fx = shapes.iter().find(|(text, _)| text == "ƒx").unwrap().1;
        click(&mut s, &ctx, fx);
        assert!(s.layer().unwrap().expressions["positionX"].enabled);
        let shapes = draw(&mut s, &ctx, vec![]);
        let field = shapes.iter().find(|(text, _)| text == "value").unwrap().1;
        click(&mut s, &ctx, field);
        draw(
            &mut s,
            &ctx,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        command: true,
                        ctrl: true,
                        ..Default::default()
                    },
                },
                egui::Event::Text("value + 42".into()),
            ],
        );
        let shapes = draw(&mut s, &ctx, vec![]);
        let apply = shapes.iter().find(|(text, _)| text == "✓").unwrap().1;
        click(&mut s, &ctx, apply);
        assert_eq!(
            s.layer().unwrap().expressions["positionX"].source,
            "value + 42"
        );
        fn key(key: egui::Key, pressed: bool) -> egui::Event {
            egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            }
        }
        fn type_formula(s: &mut Studio, ctx: &egui::Context, source: &str) {
            let shapes = draw(s, ctx, vec![]);
            let field = shapes
                .iter()
                .find(|(text, _)| text == &s.layer().unwrap().expressions["positionX"].source)
                .unwrap()
                .1;
            click(s, ctx, field);
            draw(
                s,
                ctx,
                vec![
                    egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers {
                            command: true,
                            ctrl: true,
                            ..Default::default()
                        },
                    },
                    egui::Event::Text(source.into()),
                    key(egui::Key::A, false),
                ],
            );
        }
        let revision = s.session.revision();
        type_formula(&mut s, &ctx, "value + 999");
        draw(&mut s, &ctx, vec![key(egui::Key::Escape, true)]);
        let shapes = draw(&mut s, &ctx, vec![key(egui::Key::Escape, false)]);
        assert!(
            shapes.iter().any(|(text, _)| text == "value + 42"),
            "Escape restores authored text: {shapes:?}"
        );
        assert_eq!(s.session.revision(), revision);
        type_formula(&mut s, &ctx, "value +");
        draw(&mut s, &ctx, vec![key(egui::Key::Enter, true)]);
        let shapes = draw(&mut s, &ctx, vec![key(egui::Key::Enter, false)]);
        assert_eq!(
            s.session.revision(),
            revision,
            "invalid formula cannot edit document"
        );
        assert!(
            shapes
                .iter()
                .any(|(text, _)| text.starts_with("Not applied:")),
            "inline rejection diagnostic: {shapes:?}"
        );
        let field = shapes.iter().find(|(text, _)| text == "value +").unwrap().1;
        click(&mut s, &ctx, field);
        draw(&mut s, &ctx, vec![key(egui::Key::Escape, true)]);
        let shapes = draw(&mut s, &ctx, vec![key(egui::Key::Escape, false)]);
        assert!(!shapes
            .iter()
            .any(|(text, _)| text.starts_with("Not applied:")));
        type_formula(&mut s, &ctx, "value + 84");
        draw(&mut s, &ctx, vec![key(egui::Key::Enter, true)]);
        draw(&mut s, &ctx, vec![key(egui::Key::Enter, false)]);
        assert_eq!(
            s.layer().unwrap().expressions["positionX"].source,
            "value + 84"
        );
        assert_eq!(s.session.revision(), revision + 1, "Enter commits once");
        s.session.undo(s.session.revision()).unwrap();
        let shapes = draw(&mut s, &ctx, vec![]);
        assert!(
            shapes.iter().any(|(text, _)| text == "value + 42"),
            "undo resets draft"
        );
        let edited = s.session.snapshot().document;
        assert_eq!(
            s.layer().unwrap().tracks,
            before.composition().layers[0].tracks
        );
        click(&mut s, &ctx, fx);
        assert!(!s.layer().unwrap().expressions["positionX"].enabled);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, edited);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.layer().unwrap().expressions["positionX"].source, "value");
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }

    #[test]
    fn transform_value_field_accepts_expression_text_inline() {
        let ctx = egui::Context::default();
        let mut value = 12.0;
        let mut submitted = None;
        let draw = |ctx: &egui::Context,
                    value: &mut f64,
                    submitted: &mut Option<String>,
                    events: Vec<egui::Event>| {
            let mut rect = egui::Rect::NOTHING;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let response =
                        ui.add_sized([52., 18.], icons::Number::new(value).expression(None));
                    *submitted = icons::take_expression_submission(ui, response.id);
                    rect = response.rect;
                },
            );
            output.textures_delta.clear();
            rect
        };
        let rect = draw(&ctx, &mut value, &mut submitted, vec![]);
        let point = rect.center();
        for pressed in [true, false] {
            draw(
                &ctx,
                &mut value,
                &mut submitted,
                vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        draw(
            &ctx,
            &mut value,
            &mut submitted,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        command: true,
                        ctrl: true,
                        ..Default::default()
                    },
                },
                egui::Event::Text("time * 10".into()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                },
            ],
        );
        assert_eq!(submitted.as_deref(), Some("time * 10"));
        assert_eq!(
            value, 12.0,
            "an expression does not overwrite authored value"
        );
    }
}
