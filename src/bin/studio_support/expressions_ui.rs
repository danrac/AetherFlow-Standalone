use super::*;
use aetherflow_headless::expressions::{self, Expression};
#[derive(Clone)]
struct InlineDraft {
    revision: u64,
    source: String,
    error: Option<String>,
}
/// Built-in expression library. These are literal, bounded expression
/// templates, not scripts or linked presets. Insertion leaves a normal
/// editable expression draft and uses the same validation/undo flow.
#[derive(Clone)]
struct Template {
    title: &'static str,
    source: String,
    parameters: &'static str,
}
fn numeric_templates(property: &str) -> Vec<Template> {
    let (step, amplitude) = match property {
        "opacity" | "scaleX" | "scaleY" => ("0.05", "0.05"),
        "rotation" => ("15", "15"),
        _ => ("50", "50"),
    };
    // Units for opacity are normalized 0–1, not Inspector percent.
    let bound = |s: String| if property == "opacity" {
        format!("clamp({s}, 0, 1)")
    } else if matches!(property, "scaleX"|"scaleY") {
        format!("max(0.01, {s})")
    } else { s };
    vec![
        Template { title:"Linear drift", source:bound(format!("value + time * {step}")), parameters:"Edit speed (property units per second)." },
        Template { title:"Sine oscillation", source:bound(format!("value + sin(time * 2 * pi) * {amplitude}")),parameters:"Edit amplitude and frequency multiplier; 1 cycle per second." },
        Template { title:"Stepped noise",source:bound(format!("value + noise(floor(time * 8)) * {amplitude}")), parameters:"Edit amplitude and step rate (8 Hz). Deterministic stepped noise." },
        Template { title:"Loop authored keys",source:"loop(2)".into(),parameters:"Edit loop duration in seconds. Samples authored animation." },
    ]
}
fn text_templates() -> Vec<Template> {
    vec![
        Template {title:"Frame counter",source:r#""Frame " + pad(frame, 4)"#.into(),parameters:"Edit label and padding width (1–16). At frame 24: Frame 0024."},
        Template {title:"Elapsed seconds",source:r#""Time " + format(time, 2) + " s""#.into(),parameters:"Edit decimal places (0–9). At 1.5 s: Time 1.50 s."},
        Template {title:"Authored text + counter",source:r#"value + " " + pad(frame, 3)"#.into(),parameters:"Edit separator and width. If value is Shot and frame is 12: Shot 012."},
        Template {title:"Countdown",source:r#"format(max(0, 10 - floor(time)), 0)"#.into(),parameters:"Edit duration (seconds). At 3.5 s: 7."},
    ]
}
/// One source of truth for the existing scalar/template channels. Combined
/// controls expose both independent channels; unsupported transforms (e.g.
/// Anchor Point, 3D controls) do not acquire an expression menu.
pub(super) fn expression_channels(property: &str) -> &'static [&'static str] {
    match property {
        "position" => &["positionX", "positionY"],
        "scale" => &["scaleX", "scaleY"],
        "positionX" => &["positionX"],
        "positionY" => &["positionY"],
        "scaleX" => &["scaleX"],
        "scaleY" => &["scaleY"],
        "rotation" => &["rotation"],
        "opacity" => &["opacity"],
        _ => &[],
    }
}
fn channel_label(channel: &str) -> &str {
    match channel {
        "positionX" => "Position X",
        "positionY" => "Position Y",
        "scaleX" => "Scale X",
        "scaleY" => "Scale Y",
        "rotation" => "Rotation",
        "opacity" => "Opacity",
        _ => channel,
    }
}
#[derive(Clone)]
pub(super) struct TemplateChoice {
    channel: &'static str,
    source: String,
}
const INLINE_FX_WIDTH: f32 = 22.;
const INLINE_FX_GAP: f32 = 2.;

fn numeric_template_items(
    ui: &mut egui::Ui,
    layer: &Layer,
    channel: &'static str,
    time: aetherflow_headless::document::Time,
) -> Option<TemplateChoice> {
    let mut selected = None;
    ui.push_id(channel, |ui| {
        for template in numeric_templates(channel) {
            let mut candidate = layer.clone();
            candidate.expressions.insert(channel.to_owned(), Expression {
                version: 1, enabled: true, source: template.source.clone(),
            });
            let sample = expressions::diagnostic(&candidate, channel, time);
            let label = match &sample {
                Ok(v) => format!("{} · {:.3}", template.title, v),
                Err(e) => format!("{} · unavailable: {}", template.title, e.message),
            };
            if ui.add_enabled(sample.is_ok(), egui::Button::new(label))
                .on_hover_text(format!("{}\n{}", template.parameters, template.source)).clicked()
            {
                selected = Some(TemplateChoice { channel, source: template.source });
                ui.close();
            }
        }
    });
    selected
}

/// Render the existing property label and a compact menu in its label column.
/// The timeline label still selects keys; the Inspector label is non-editing.
/// Keep the numeric-field origin fixed by reserving the button inside the
/// existing column, rather than adding a separate row or moving the ruler.
pub(super) fn property_template_label(
    ui: &mut egui::Ui,
    width: f32,
    title: &str,
    layer: Option<&Layer>,
    property: &str,
    time: aetherflow_headless::document::Time,
    select_keys: bool,
) -> (bool, Option<TemplateChoice>) {
    let channels = expression_channels(property);
    let has_menu = layer.is_some() && !channels.is_empty();
    let spacing = ui.spacing().item_spacing.x;
    let label_width = if has_menu {
        ui.spacing_mut().item_spacing.x = INLINE_FX_GAP;
        // Inspector uses a plain label, not a button. Reserving button
        // padding for it shifts egui's sized-label text inward; measure its
        // actual Body galley and only retain padding for Timeline's button.
        let font = if select_keys {egui::TextStyle::Button} else {egui::TextStyle::Body}.resolve(ui.style());
        let color = ui.visuals().text_color();
        let natural = ui.fonts_mut(|fonts| fonts.layout_no_wrap(title.to_owned(), font, color).size().x)
            + if select_keys {2. * ui.spacing().button_padding.x} else {0.};
        natural.min((width - INLINE_FX_WIDTH - INLINE_FX_GAP).max(0.))
    } else { width };
    let label = if select_keys {
        ui.add_sized([label_width, 20.], egui::Button::new("").left_text(title).truncate().frame(false))
            .on_hover_text(format!("{title} · Select all keyframes for this property"))
    } else {
        ui.add_sized([label_width, 20.], egui::Label::new(title).truncate()
            .halign(egui::Align::LEFT).sense(egui::Sense::hover())).on_hover_text(title)
    };
    let mut selected = None;
    if let Some(layer) = layer.filter(|_| has_menu) {
        ui.push_id((&layer.id, property, "inline-template-menu"), |ui| {
            let authored = channels.iter().filter_map(|channel| layer.expressions.get(*channel)).count();
            let enabled = channels.iter().filter(|channel| layer.expressions.get(**channel).is_some_and(|e| e.enabled)).count();
            let color = if enabled > 0 { Color32::from_rgb(237, 162, 105) }
                else { ui.visuals().text_color() };
            let button = egui::Button::new(egui::RichText::new("ƒx").small().color(color))
                .small().min_size(egui::vec2(INLINE_FX_WIDTH, 18.));
            let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                for (index, &channel) in channels.iter().enumerate() {
                    if index > 0 { ui.separator(); }
                    if channels.len() > 1 { ui.strong(channel_label(channel)); }
                    if let Some(choice) = numeric_template_items(ui, layer, channel, time) {
                        selected = Some(choice);
                        break;
                    }
                }
            });
            let status = if authored == 0 { "No expression" } else if enabled == 0 { "Expression bypassed" }
                else if enabled == authored && authored == channels.len() { "Expression enabled" }
                else { "Some channels enabled" };
            let accessible = format!("Expression templates for {title} · {status}");
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &accessible));
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(
                egui::Id::new(("inline-fx-test", property)), (label.rect, response.rect, response.id),
            ));
            response.on_hover_text(format!("{accessible}\nEmpty channel: apply a validated template. Existing expression: insert into its draft; Apply to commit."));
        });
    }
    ui.spacing_mut().item_spacing.x = spacing;
    (select_keys && label.clicked(), selected)
}
pub(super) fn has_authored_expression(layer: &Layer, property: &str) -> bool {
    expression_channels(property).iter().any(|channel| layer.expressions.contains_key(*channel))
}
/// Insert a curated typed text formula into a caller-owned draft. Caller
/// applies after evaluating the draft at the current composition time/frame.
pub(super) fn text_expression_library(ui:&mut egui::Ui, source:&mut String)->bool{
    let mut changed=false;
    ui.menu_button("Text expression library",|ui|{
        for template in text_templates(){
            let valid=expressions::validate_text_source(&template.source).is_ok();
            if ui.add_enabled(valid,egui::Button::new(template.title)).on_hover_text(format!("{}\n{}",template.parameters,template.source)).clicked(){
                *source=template.source;
                changed=true;
                ui.close();
            }
        }
    });
    changed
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

    pub(super) fn inline_expressions(
        &mut self, ui: &mut egui::Ui, layer: &Layer, property: &str, choice: Option<TemplateChoice>,
    ) {
        for &channel in expression_channels(property) {
            let selected = choice.as_ref().filter(|choice| choice.channel == channel);
            // Unauthored channels use only the adjacent compact menu. Keep
            // the original template application semantics and native Undo.
            let Some(authored) = layer.expressions.get(channel) else {
                if let Some(choice) = selected {
                    self.apply(vec![Command::Expression {
                        layer: layer.id.clone(), property: channel.into(),
                        value: Some(Expression { version: 1, enabled: true, source: choice.source.clone() }),
                    }]);
                }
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
                if let Some(choice) = selected {
                    // Existing-expression templates are draft insertion only;
                    // the original Apply, Enter, Escape, bypass and remove
                    // actions retain their validation and Undo semantics.
                    draft.source = choice.source.clone();
                    draft.error = None;
                }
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
                    ui.small(channel_label(channel));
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
    fn curated_expression_library_templates_validate_and_evaluate() {
        let doc=aetherflow_headless::editor::blank();
        let layer=&doc.composition().layers[0];
        let t=aetherflow_headless::document::Time::new(3,2).unwrap();
        for property in expressions::PROPERTIES {
            for template in numeric_templates(property) {
                assert!(expressions::validate_source(&template.source).is_ok(),"{}",template.title);
                let mut candidate=layer.clone();
                candidate.expressions.insert(property.into(),Expression{version:1,enabled:true,source:template.source});
                assert!(expressions::diagnostic(&candidate,property,t).is_ok(),"{} {}",property,template.title);
            }
        }
        for template in text_templates() {
            assert!(expressions::validate_text_source(&template.source).is_ok(),"{}",template.title);
            assert!(expressions::evaluate_text_source(layer,&Expression{version:2,enabled:true,source:template.source},t,36,"Shot").is_ok());
        }
    }
    #[test]
    fn compact_template_layout_keeps_value_origin_and_rows_for_all_supported_transforms() {
        let doc = aetherflow_headless::editor::blank();
        let layer = &doc.composition().layers[0];
        let time = aetherflow_headless::document::Time::new(0, 1).unwrap();
        let properties = [("position","Position"),("positionX","Position X"),("positionY","Position Y"),
            ("scale","Scale"),("scaleX","Scale X"),("scaleY","Scale Y"),
            ("rotation","Rotation"),("opacity","Opacity"),("anchor","Anchor Point")];
        for width in [260., 340., 440.] {
            for select_keys in [false, true] {
                let ctx = egui::Context::default();
                let mut values = Vec::new();
                let mut row_heights = Vec::new();
                let _ = ctx.run_ui(Default::default(), |ui| {
                    for (property, title) in properties {
                        let origin = ui.cursor().min;
                        let row = ui.allocate_ui_with_layout(
                            egui::vec2(width, icons::PROPERTY_ROW_HEIGHT),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| icons::property_columns(
                                ui, icons::PROPERTY_ANIMATION_GUTTER, |_| {},
                                |ui, w| {
                                    let result = property_template_label(ui, w, title, Some(layer), property, time, select_keys);
                                    assert!(!result.0 && result.1.is_none());
                                },
                                |ui| ui.allocate_exact_size(egui::vec2(36., 20.), egui::Sense::hover()).0,
                            ),
                        );
                        values.push(row.inner);
                        row_heights.push(ui.cursor().min.y - origin.y);
                    }
                });
                for (i, (property, _)) in properties.iter().enumerate() {
                    let info = ctx.data(|data| data.get_temp::<(egui::Rect, egui::Rect, egui::Id)>(egui::Id::new(("inline-fx-test", *property))));
                    if *property == "anchor" {
                        assert!(info.is_none(), "no unsupported Anchor fx");
                        continue;
                    }
                    let (label, fx, _) = info.expect("supported property has inline fx");
                    assert!(fx.left() >= label.right() - 0.5 && fx.left() - label.right() <= 3., "{property} label={label:?} fx={fx:?}");
                    assert!(fx.right() <= values[i].left() + 0.5, "{property} fx must not shift or overlap value {:?}", values[i]);
                    assert!((fx.center().y-label.center().y).abs() <= 2., "{property}: same row");
                    assert!(fx.width() <= 26. && fx.height() <= icons::PROPERTY_ROW_HEIGHT+0.5, "compact {property}: {fx:?}");
                }
                assert!(values.iter().all(|v| (v.left()-values[0].left()).abs() < 0.5));
                assert!(row_heights.iter().all(|h| (h-row_heights[0]).abs() < 0.5), "no extra template rows: {row_heights:?}");
            }
        }
        assert_eq!(expression_channels("position"), &["positionX","positionY"]);
        assert_eq!(expression_channels("scale"), &["scaleX","scaleY"]);
        assert!(expression_channels("anchor").is_empty());
        assert!(expression_channels("objectPositionX").is_empty());
    }

    #[test]
    fn adjacent_fx_popup_independently_applies_new_channel_and_inserts_existing_draft() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.selected = s.session.snapshot().document.composition().layers[0].id.clone();
        let ctx = egui::Context::default();
        fn draw(s: &mut Studio, ctx: &egui::Context, property: &str, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
            let layer = s.layer().unwrap();
            let t = s.time();
            let mut output = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                let mut selected = None;
                ui.horizontal(|ui| {
                    selected = property_template_label(ui, 150., channel_label(property), Some(&layer), property, t, true).1;
                });
                s.inline_expressions(ui, &layer, property, selected);
            });
            output.textures_delta.clear();
            output.shapes.iter().filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some((text.galley.text().into(), text.pos+egui::vec2(3.,3.)))
                } else { None }
            }).collect()
        }
        fn click(s:&mut Studio,ctx:&egui::Context,property:&str,pos:egui::Pos2)->Vec<(String,egui::Pos2)> {
            let mut shapes=Vec::new();
            for pressed in [true,false] {
                shapes=draw(s,ctx,property,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{
                    pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);
            }
            shapes
        }
        fn choose(s:&mut Studio,ctx:&egui::Context,property:&str,name:&str) {
            draw(s,ctx,property,Vec::new());
            let (_, rect, _) = ctx.data(|data| data.get_temp::<(egui::Rect,egui::Rect,egui::Id)>(egui::Id::new(("inline-fx-test",property)))).unwrap();
            click(s,ctx,property,rect.center());
            let shapes=draw(s,ctx,property,Vec::new());
            let item=shapes.iter().find(|(text,_)|text.starts_with(name)).unwrap_or_else(||panic!("menu item missing {name}: {shapes:?}")).1;
            click(s,ctx,property,item);
        }
        let initial=s.layer().unwrap();
        let initial_shapes=draw(&mut s,&ctx,"positionX",Vec::new());
        assert!(!initial_shapes.iter().any(|(t,_)|t.contains("Apply position")||t=="Insert expression template"));
        let (_, _, menu_id)=ctx.data(|data| data.get_temp::<(egui::Rect,egui::Rect,egui::Id)>(egui::Id::new(("inline-fx-test","positionX")))).unwrap();
        ctx.memory_mut(|memory| memory.request_focus(menu_id));
        assert!(ctx.memory(|memory|memory.has_focus(menu_id)), "inline button is focusable");
        draw(&mut s,&ctx,"positionX",vec![egui::Event::Key{key:egui::Key::Enter,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
        let opened=draw(&mut s,&ctx,"positionX",vec![egui::Event::Key{key:egui::Key::Enter,physical_key:None,pressed:false,repeat:false,modifiers:Default::default()}]);
        assert!(opened.iter().any(|(t,_)|t.starts_with("Linear drift")), "keyboard opens same popup: {opened:?}");
        draw(&mut s,&ctx,"positionX",vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
        draw(&mut s,&ctx,"positionX",vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:false,repeat:false,modifiers:Default::default()}]);
        choose(&mut s,&ctx,"positionX","Linear drift");
        assert_eq!(s.layer().unwrap().expressions["positionX"].source,"value + time * 50");
        assert!(!s.layer().unwrap().expressions.contains_key("positionY"));
        choose(&mut s,&ctx,"positionY","Sine oscillation");
        assert!(s.layer().unwrap().expressions["positionY"].source.contains("sin("));
        let before=s.layer().unwrap();
        let revision=s.session.revision();
        choose(&mut s,&ctx,"positionX","Stepped noise");
        assert_eq!(s.session.revision(),revision,"existing expression inserts a draft only");
        assert_eq!(s.layer().unwrap().expressions,before.expressions);
        let shapes=draw(&mut s,&ctx,"positionX",Vec::new());
        assert!(shapes.iter().any(|(t,_)|t.contains("noise(")),"draft visible: {shapes:?}");
        let apply=shapes.iter().find(|(t,_)|t=="✓").unwrap().1;
        click(&mut s,&ctx,"positionX",apply);
        assert!(s.layer().unwrap().expressions["positionX"].source.contains("noise("));
        assert_eq!(s.layer().unwrap().expressions["positionY"],before.expressions["positionY"]);
        assert_eq!(s.layer().unwrap().tracks,initial.tracks);
        // Native undo retains the original independent authored expression.
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.layer().unwrap().expressions,before.expressions);
    }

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
                    s.inline_expressions(ui, &layer, "positionX", None);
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
