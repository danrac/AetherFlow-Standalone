use super::*;
fn studio() -> Studio {
    let (tx, _) = mpsc::sync_channel(1);
    let (_, rx) = mpsc::sync_channel(1);
    let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
    s.sync_fields();
    s
}

#[test]
fn studio_3d_parent_assignment_uses_replace_document_history() {
    let mut s = studio();
    let mut doc = s.session.snapshot().document;
    let child_id = s.selected.clone();
    let parent_id = editor::unique_layer_id(&doc);
    editor::feature(&mut doc, "scene-3d.v1");
    editor::feature(&mut doc, "object-transform-3d.v1");
    editor::feature(&mut doc, "null-items.v1");
    let mut parent = doc.composition().layers[0].clone();
    parent.id = parent_id.clone();
    parent.name = "Null Parent".into();
    parent.kind = "null".into();
    parent.source = None;
    parent.scene_3d = true;
    parent.object_transform = Some(Default::default());
    parent.position = [0., 0.];
    let child = doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == child_id)
        .unwrap();
    child.scene_3d = true;
    child.object_transform = Some(Default::default());
    doc.composition_mut().layers.push(parent);
    doc.composition_mut().layer_order.push(parent_id.clone());
    doc.validate().unwrap();
    s.session = Session::new(doc).unwrap();
    s.sync_fields();

    let before = s.session.snapshot().document;
    let bound = aetherflow_headless::parenting3d::assign(
        &before,
        &child_id,
        Some(&parent_id),
        Time::new(0, 1).unwrap(),
    )
    .unwrap();
    let history = s.session.history().current;
    s.replace_project(bound);
    assert_eq!(s.session.history().current, history + 1);
    assert_eq!(
        aetherflow_headless::parenting3d::link(&s.session.snapshot().document, &child_id)
            .unwrap()
            .parent,
        Some(parent_id.clone())
    );
    s.session.undo(s.session.revision()).unwrap();
    assert!(
        aetherflow_headless::parenting3d::link(&s.session.snapshot().document, &child_id).is_none()
    );
    s.session.redo(s.session.revision()).unwrap();
    assert_eq!(
        aetherflow_headless::parenting3d::link(&s.session.snapshot().document, &child_id)
            .unwrap()
            .parent,
        Some(parent_id.clone())
    );
    let mut toggled_parent = s.session.snapshot().document;
    toggled_parent
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == parent_id)
        .unwrap()
        .scene_3d = false;
    s.replace_project(toggled_parent);
    assert_eq!(s.status, "Edit applied · Cmd+Z to undo");
    assert!(
        aetherflow_headless::parenting3d::link(&s.session.snapshot().document, &child_id).is_none()
    );
    s.session.snapshot().document.validate().unwrap();
}
fn button(p: egui::Pos2, pressed: bool, shift: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers {
            shift,
            ..Default::default()
        },
    }
}
fn draw_effects(
    s: &mut Studio,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> std::collections::BTreeMap<String, egui::Pos2> {
    draw_effects_with_height(s, ctx, events, 700.0)
}

fn draw_effects_with_height(
    s: &mut Studio,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    height: f32,
) -> std::collections::BTreeMap<String, egui::Pos2> {
    ctx.data_mut(|data| {
        data.remove::<Vec<(String, Rect)>>(egui::Id::new("effect_checkbox_test_rects"));
    });
    let modifiers = events
        .iter()
        .rev()
        .find_map(|e| {
            if let egui::Event::PointerButton { modifiers, .. } = e {
                Some(*modifiers)
            } else {
                None
            }
        })
        .unwrap_or_default();
    let mut events = events;
    events.insert(0, egui::Event::ModifiersChanged(modifiers));
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500., height),
            )),
            events,
            ..Default::default()
        },
        |root| {
            s.app_shortcuts(ctx);
            egui::CentralPanel::default().show(root, |ui| {
                s.ux.panel_regions
                    .insert("Effects".into(), (ui.max_rect(), ui.layer_id()));
                s.effects_controls(ui);
            });
        },
    );
    let labels = output
        .shapes
        .iter()
        .filter_map(|shape| {
            if let egui::Shape::Text(t) = &shape.shape {
                Some((t.galley.text().to_owned(), t.pos + egui::vec2(4., 5.)))
            } else {
                None
            }
        })
        .collect();
    output.textures_delta.clear();
    labels
}
fn fixture_effects() -> Studio {
    fixture_effect_kinds(&["exposure", "invert", "grayscale"])
}

fn fixture_effect_kinds(kinds: &[&str]) -> Studio {
    let mut s = studio();
    let mut d = s.session.snapshot().document;
    let id = s.selected.clone();
    d.composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap()
        .effects = kinds
        .iter()
        .map(|kind| aetherflow_headless::effects::default_effect(kind))
        .collect();
    editor::feature(&mut d, "color-effects.v1");
    editor::feature(&mut d, "image-effects.v1");
    editor::feature(&mut d, "roto-effect.v1");
    s.replace_project(d);
    s
}

#[test]
fn layer_effect_inspector_routes_color_adjustments_through_shared_controls() {
    let mut s = fixture_effect_kinds(&[
        "studio.aetherflow.levels",
        "studio.aetherflow.hue-saturation",
    ]);
    let selected = s.selected.clone();
    let time = s.time();
    let mut doc = s.session.snapshot().document;
    let hue = &mut doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == selected)
        .unwrap()
        .effects[1];
    workspace::set_effect_numeric_key(hue, "colorize", time, serde_json::json!(0.0));
    s.replace_project(doc);

    let ctx = egui::Context::default();
    let draw = |s: &mut Studio, events| draw_effects_with_height(s, &ctx, events, 1100.0);
    let labels = draw(&mut s, vec![]);
    assert!(labels.contains_key("RGB overlay"));
    assert!(labels.contains_key("Input Black"));
    assert!(labels.contains_key("Colorize"));
    assert!(!labels.contains_key("Amount"));

    let reds = labels["Reds"];
    for pressed in [true, false] {
        draw(
            &mut s,
            vec![
                egui::Event::PointerMoved(reds),
                button(reds, pressed, false),
            ],
        );
    }
    assert!(draw(&mut s, vec![]).contains_key("Feather left"));

    let colorize = draw(&mut s, vec![])["Colorize"];
    for pressed in [true, false] {
        draw(
            &mut s,
            vec![
                egui::Event::PointerMoved(colorize),
                button(colorize, pressed, false),
            ],
        );
    }
    draw(&mut s, vec![]);
    let enable_checkbox = workspace::effect_checkbox_rect(&ctx, "colorize")
        .expect("Colorize checkbox response was recorded")
        .center();
    let history_before = s.session.history().current;
    for pressed in [true, false] {
        draw(
            &mut s,
            vec![
                egui::Event::PointerMoved(enable_checkbox),
                button(enable_checkbox, pressed, false),
            ],
        );
    }
    let after = s.session.snapshot().document;
    let hue = &after
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == selected)
        .unwrap()
        .effects[1];
    assert_eq!(
        hue.animation["colorize"]
            .keys
            .iter()
            .find(|key| key.time == time)
            .unwrap()
            .value
            .as_f64(),
        Some(1.0)
    );
    assert_eq!(s.session.history().current, history_before + 1);
    s.history(false);
    let undone = s.session.snapshot().document;
    let hue = &undone
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == selected)
        .unwrap()
        .effects[1];
    assert_eq!(
        hue.animation["colorize"]
            .keys
            .iter()
            .find(|key| key.time == time)
            .unwrap()
            .value
            .as_f64(),
        Some(0.0)
    );
}

fn number_frame(
    ctx: &egui::Context,
    value: &mut f64,
    mut events: Vec<egui::Event>,
) -> (egui::Response, egui::FullOutput) {
    let modifiers = events
        .iter()
        .rev()
        .find_map(|event| match event {
            egui::Event::PointerButton { modifiers, .. } => Some(*modifiers),
            _ => None,
        })
        .unwrap_or_default();
    events.insert(0, egui::Event::ModifiersChanged(modifiers));
    let mut response = None;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(320., 100.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| {
                response = Some(ui.add(icons::Number::new(value).range(-10. ..=10.).speed(0.1)));
            });
        },
    );
    output.textures_delta.clear();
    (response.unwrap(), output)
}

fn number_key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }
}

fn assert_accesskit_focus_is_in_tree(output: &egui::FullOutput) {
    let update = output
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("AccessKit update is enabled for this regression");
    assert!(
        update
            .nodes
            .iter()
            .any(|(node_id, _)| node_id == &update.focus),
        "focused AccessKit node {:?} must be included in this frame's tree",
        update.focus
    );
}

fn click_number(ctx: &egui::Context, value: &mut f64) -> egui::Response {
    let (initial, _) = number_frame(ctx, value, vec![]);
    let p = initial.rect.center();
    number_frame(
        ctx,
        value,
        vec![egui::Event::PointerMoved(p), button(p, true, false)],
    );
    number_frame(ctx, value, vec![button(p, false, false)]);
    number_frame(ctx, value, vec![]).0
}

fn draw_single_effect_parameters(
    s: &mut Studio,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> (egui::Rect, egui::Rect) {
    let layer_id = s.selected.clone();
    let mut document = s.session.snapshot().document;
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let mut effect = layer.effects[0].clone();
    let mut changed = false;
    let mut focus_target = None;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500., 300.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| {
                workspace::effect_parameters(ui, &mut effect, &mut changed);
                focus_target = Some(ui.button("Commit focus"));
            });
        },
    );
    if changed {
        document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects[0] = effect;
        s.replace_project(document);
    }
    let rect = number_responses(ctx)
        .into_iter()
        .next()
        .map(|response| response.rect);
    output.textures_delta.clear();
    (
        rect.expect("numeric effect field response"),
        focus_target.unwrap().rect,
    )
}

fn draw_particle_parameters(
    s: &mut Studio,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> std::collections::BTreeMap<String, egui::Pos2> {
    let layer_id = s.selected.clone();
    let mut document = s.session.snapshot().document;
    let layer_index = document
        .composition()
        .layers
        .iter()
        .position(|layer| layer.id == layer_id)
        .unwrap();
    let mut effect = document.composition().layers[layer_index].effects[0].clone();
    let mut changed = false;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500., 700.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| {
                workspace::effect_parameters(ui, &mut effect, &mut changed);
            });
        },
    );
    if changed {
        document.composition_mut().layers[layer_index].effects[0] = effect;
        if document.composition().layers[layer_index].effects[0]
            .particle_appearance
            .is_some()
        {
            editor::feature(&mut document, "particle-appearance.v1");
        }
        if document.composition().layers[layer_index].effects[0]
            .particle_over_life
            .is_some()
        {
            editor::feature(&mut document, "particle-over-life.v1");
        }
        s.replace_project(document);
    }
    let labels = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                text.pos + text.galley.size() * 0.5,
            )),
            _ => None,
        })
        .collect();
    output.textures_delta.clear();
    labels
}

fn effect_number_rects(s: &mut Studio, ctx: &egui::Context, width: f32) -> Vec<egui::Rect> {
    let snapshot = s.session.snapshot();
    let layer = snapshot
        .document
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == s.selected)
        .unwrap()
        .clone();
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 700.),
            )),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| {
                s.layer_effect_controls(ui, &layer);
            });
        },
    );
    let fields = number_responses(ctx)
        .into_iter()
        .map(|response| response.rect)
        .collect();
    output.textures_delta.clear();
    fields
}

fn number_responses(ctx: &egui::Context) -> Vec<egui::Response> {
    let order_key = ctx.viewport_id().0.with("number_field_order");
    let (_, ids) = ctx
        .data(|data| data.get_temp::<(u64, Vec<egui::Id>)>(order_key))
        .unwrap_or_default();
    ids.into_iter()
        .filter_map(|id| ctx.read_response(id))
        .collect()
}

fn two_number_frame(
    ctx: &egui::Context,
    values: &mut [f64; 2],
    events: Vec<egui::Event>,
) -> (egui::Response, egui::Response, egui::FullOutput) {
    let mut responses = None;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(320., 100.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| {
                let first = ui.add(icons::Number::new(&mut values[0]).range(0. ..=1.));
                ui.add_space(8.0);
                let second = ui.add(icons::Number::new(&mut values[1]).range(0. ..=1.));
                responses = Some((first, second));
            });
        },
    );
    let (first, second) = responses.unwrap();
    output.textures_delta.clear();
    (first, second, output)
}

fn tab_key(shift: bool) -> Vec<egui::Event> {
    let modifiers = egui::Modifiers {
        shift,
        ..Default::default()
    };
    vec![
        egui::Event::ModifiersChanged(modifiers),
        egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        },
    ]
}

#[test]
fn shared_number_click_selects_exact_value_and_commits_one_edit() {
    let ctx = egui::Context::default();
    let mut value = 0.125_f64;
    let (initial, _) = number_frame(&ctx, &mut value, vec![]);
    let p = initial.rect.center();
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(p), button(p, true, false)],
    );
    number_frame(&ctx, &mut value, vec![button(p, false, false)]);
    let (focused, _) = number_frame(&ctx, &mut value, vec![]);
    assert!(ctx.memory(|memory| memory.has_focus(focused.id.with("edit"))));
    let state =
        egui::TextEdit::load_state(&ctx, focused.id.with("edit")).expect("focused edit state");
    let range = state
        .cursor
        .char_range()
        .expect("selection")
        .as_sorted_char_range();
    assert_eq!(range.start.0, 0);
    assert_eq!(range.end.0, "0.125".chars().count());

    number_frame(&ctx, &mut value, vec![egui::Event::Text("0.625".into())]);
    assert_eq!(value, 0.125, "typing is staged until a commit");
    number_frame(&ctx, &mut value, vec![number_key(egui::Key::Enter)]);
    assert_eq!(value, 0.625);

    let focused = click_number(&ctx, &mut value);
    assert!(ctx.memory(|memory| memory.has_focus(focused.id.with("edit"))));
    number_frame(&ctx, &mut value, vec![egui::Event::Text("99".into())]);
    number_frame(&ctx, &mut value, vec![number_key(egui::Key::Enter)]);
    assert_eq!(
        value, 10.0,
        "valid values commit within the configured bounds"
    );
}

#[test]
fn shared_number_accesskit_focus_tracks_nodes_through_edit_transitions() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut value = 60.0_f64;

    let (initial, output) = number_frame(&ctx, &mut value, vec![]);
    assert_accesskit_focus_is_in_tree(&output);
    let p = initial.rect.center();
    let (_, output) = number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(p), button(p, true, false)],
    );
    assert_accesskit_focus_is_in_tree(&output);
    let (_, output) = number_frame(&ctx, &mut value, vec![button(p, false, false)]);
    assert_accesskit_focus_is_in_tree(&output);

    // A click switches from the compact DragValue to a TextEdit on the next
    // frame. Its focus must not be announced before its accessibility node is
    // part of the emitted tree.
    let (focused, output) = number_frame(&ctx, &mut value, vec![]);
    assert_accesskit_focus_is_in_tree(&output);
    assert!(ctx.memory(|memory| memory.has_focus(focused.id.with("edit"))));

    let command_a = egui::Modifiers {
        command: true,
        ..Default::default()
    };
    let (_, output) = number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: command_a,
        }],
    );
    assert_accesskit_focus_is_in_tree(&output);
    let (_, output) = number_frame(&ctx, &mut value, vec![egui::Event::Text("80".into())]);
    assert_accesskit_focus_is_in_tree(&output);
    assert_eq!(value, 60.0, "typing remains staged until commit");

    let (_, output) = number_frame(&ctx, &mut value, vec![number_key(egui::Key::Enter)]);
    assert_accesskit_focus_is_in_tree(&output);
    assert_eq!(value, 10.0, "the existing configured range is preserved");
    let (_, output) = number_frame(&ctx, &mut value, vec![]);
    assert_accesskit_focus_is_in_tree(&output);

    let focused = click_number(&ctx, &mut value);
    assert!(ctx.memory(|memory| memory.has_focus(focused.id.with("edit"))));
    let (_, output) = number_frame(&ctx, &mut value, vec![number_key(egui::Key::Escape)]);
    assert_accesskit_focus_is_in_tree(&output);
    let (_, output) = number_frame(&ctx, &mut value, vec![]);
    assert_accesskit_focus_is_in_tree(&output);

    // Removing a focused conditional field drops its pending compact/editor
    // handoff instead of retaining focus on an ID that is no longer emitted.
    let focused = click_number(&ctx, &mut value);
    assert!(ctx.memory(|memory| memory.has_focus(focused.id.with("edit"))));
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(320., 100.),
            )),
            ..Default::default()
        },
        |_root| {},
    );
    assert_accesskit_focus_is_in_tree(&output);
    output.textures_delta.clear();
}

#[test]
fn shared_number_accesskit_focus_survives_forward_and_reverse_tab_editing() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut values = [0.25, 0.5];

    let (_, _, output) = two_number_frame(&ctx, &mut values, vec![]);
    assert_accesskit_focus_is_in_tree(&output);
    let (first, _, output) = two_number_frame(&ctx, &mut values, tab_key(false));
    assert_accesskit_focus_is_in_tree(&output);
    assert!(first.has_focus());
    let (_, second, output) = two_number_frame(&ctx, &mut values, tab_key(false));
    assert_accesskit_focus_is_in_tree(&output);
    assert!(second.has_focus());
    let (_, _, output) = two_number_frame(&ctx, &mut values, tab_key(true));
    assert_accesskit_focus_is_in_tree(&output);
    let (first, _, output) = two_number_frame(&ctx, &mut values, vec![]);
    assert_accesskit_focus_is_in_tree(&output);
    assert!(
        first.has_focus(),
        "Shift+Tab returns to the first numeric field"
    );

    let (_, _, output) = two_number_frame(&ctx, &mut values, vec![number_key(egui::Key::Enter)]);
    assert_accesskit_focus_is_in_tree(&output);
    let (_, _, output) =
        two_number_frame(&ctx, &mut values, vec![egui::Event::Text("0.75".into())]);
    assert_accesskit_focus_is_in_tree(&output);
    assert_eq!(values[0], 0.25, "typing remains staged");

    let (_, second, output) = two_number_frame(&ctx, &mut values, tab_key(false));
    assert_accesskit_focus_is_in_tree(&output);
    assert_eq!(values[0], 0.75, "Tab commits the first field");
    assert!(ctx.memory(|memory| memory.has_focus(second.id.with("edit"))));
    let (_, _, output) =
        two_number_frame(&ctx, &mut values, vec![egui::Event::Text("0.625".into())]);
    assert_accesskit_focus_is_in_tree(&output);
    assert_eq!(
        values[1], 0.5,
        "the next field receives immediate typing but stages it"
    );

    let (_, _, output) = two_number_frame(&ctx, &mut values, tab_key(true));
    assert_accesskit_focus_is_in_tree(&output);
    assert_eq!(values[1], 0.625, "Shift+Tab commits the second field");
    let (_, _, output) = two_number_frame(&ctx, &mut values, vec![egui::Event::Text("0.5".into())]);
    assert_accesskit_focus_is_in_tree(&output);
    assert_eq!(
        values[0], 0.75,
        "typing remains staged in the previous field"
    );
    let (_, _, output) = two_number_frame(&ctx, &mut values, vec![number_key(egui::Key::Enter)]);
    assert_accesskit_focus_is_in_tree(&output);
    assert_eq!(
        values[0], 0.5,
        "the previous field receives immediate typing"
    );
}

#[test]
fn shared_number_escape_and_invalid_input_keep_stored_value() {
    let ctx = egui::Context::default();
    let mut value = 0.25_f64;
    let (initial, _) = number_frame(&ctx, &mut value, vec![]);
    let p = initial.rect.center();
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(p), button(p, true, false)],
    );
    number_frame(&ctx, &mut value, vec![button(p, false, false)]);
    number_frame(&ctx, &mut value, vec![]);
    number_frame(&ctx, &mut value, vec![egui::Event::Text("0.9".into())]);
    number_frame(&ctx, &mut value, vec![number_key(egui::Key::Escape)]);
    assert_eq!(value, 0.25);

    // A blank edit cannot be parsed as zero or committed.
    let focused = click_number(&ctx, &mut value);
    assert!(ctx.memory(|memory| memory.has_focus(focused.id.with("edit"))));
    number_frame(&ctx, &mut value, vec![number_key(egui::Key::Backspace)]);
    number_frame(&ctx, &mut value, vec![number_key(egui::Key::Enter)]);
    assert_eq!(value, 0.25);
}

#[test]
fn shared_number_selects_full_roundtrip_text_for_f64_and_f32() {
    let ctx = egui::Context::default();
    let mut precise = 0.123_456_789_012_345_6_f64;
    let focused = click_number(&ctx, &mut precise);
    let state = egui::TextEdit::load_state(&ctx, focused.id.with("edit")).expect("f64 edit state");
    let selection = state.cursor.char_range().unwrap().as_sorted_char_range();
    let exact = precise.to_string();
    assert_eq!(selection.start.0, 0);
    assert_eq!(selection.end.0, exact.chars().count());
    number_frame(&ctx, &mut precise, vec![number_key(egui::Key::Enter)]);
    assert_eq!(
        precise, 0.123_456_789_012_345_6_f64,
        "opening and closing without edits is lossless"
    );

    let mut single_precision = 0.1_f32;
    let mut response = None;
    let mut frame = |events: Vec<egui::Event>| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320., 100.),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    response = Some(ui.add(icons::Number::new(&mut single_precision)));
                });
            },
        );
        output.textures_delta.clear();
        response.take().unwrap()
    };
    let p = frame(vec![]).rect.center();
    frame(vec![egui::Event::PointerMoved(p), button(p, true, false)]);
    frame(vec![button(p, false, false)]);
    let focused = frame(vec![]);
    let state = egui::TextEdit::load_state(&ctx, focused.id.with("edit")).expect("f32 edit state");
    let selection = state.cursor.char_range().unwrap().as_sorted_char_range();
    assert_eq!(selection.start.0, 0);
    assert_eq!(selection.end.0, "0.1".chars().count());
}

#[test]
fn shared_number_scrub_commits_once_and_shift_uses_fine_precision() {
    let ctx = egui::Context::default();
    let mut value = 0.0_f64;
    let (initial, _) = number_frame(&ctx, &mut value, vec![]);
    let start = initial.rect.center();
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    let (preview, _) = number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(start + egui::vec2(20.0, 0.0))],
    );
    assert_eq!(value, 2.0, "scrubbing updates the live value while moving");
    assert!(preview.changed());
    let (released, _) = number_frame(
        &ctx,
        &mut value,
        vec![button(start + egui::vec2(20.0, 0.0), false, false)],
    );
    assert!(
        !released.changed(),
        "the final frame does not create an extra commit"
    );
    assert!((value - 2.0).abs() < 1e-9);

    let (initial, _) = number_frame(&ctx, &mut value, vec![]);
    let start = initial.rect.center();
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(start), button(start, true, true)],
    );
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(start + egui::vec2(20.0, 0.0))],
    );
    number_frame(
        &ctx,
        &mut value,
        vec![button(start + egui::vec2(20.0, 0.0), false, true)],
    );
    assert!(
        (value - 2.2).abs() < 1e-9,
        "Shift scrubs at one tenth sensitivity: {value}"
    );
}

#[test]
fn shared_number_subthreshold_pointer_motion_remains_a_click() {
    let ctx = egui::Context::default();
    let mut value = 0.125_f64;
    let (initial, _) = number_frame(&ctx, &mut value, vec![]);
    let start = initial.rect.center();
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(start + egui::vec2(2.0, 0.0))],
    );
    let (released, _) = number_frame(
        &ctx,
        &mut value,
        vec![button(start + egui::vec2(2.0, 0.0), false, false)],
    );
    assert!(released.clicked());
    number_frame(&ctx, &mut value, vec![]);
    assert!(ctx.memory(|memory| memory.has_focus(released.id.with("edit"))));
    assert_eq!(value, 0.125);
}

#[test]
fn shared_number_large_unsigned_formats_without_signed_cast() {
    let ctx = egui::Context::default();
    let mut value = i64::MAX as u64 + 1;
    let mut response = None;
    let mut frame = |events: Vec<egui::Event>| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320., 100.),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    response = Some(ui.add(icons::Number::new(&mut value)));
                });
            },
        );
        output.textures_delta.clear();
        response.take().unwrap()
    };
    let p = frame(vec![]).rect.center();
    frame(vec![egui::Event::PointerMoved(p), button(p, true, false)]);
    frame(vec![button(p, false, false)]);
    let focused = frame(vec![]);
    let state = egui::TextEdit::load_state(&ctx, focused.id.with("edit")).unwrap();
    let selection = state.cursor.char_range().unwrap().as_sorted_char_range();
    let exact = "9223372036854775808";
    assert_eq!(selection.start.0, 0);
    assert_eq!(selection.end.0, exact.len());
    frame(vec![number_key(egui::Key::Enter)]);
    assert_eq!(value, i64::MAX as u64 + 1);
}

#[test]
fn shared_number_tab_and_shift_tab_focus_numeric_fields() {
    let ctx = egui::Context::default();
    let mut values = [0.25, 0.5];
    two_number_frame(&ctx, &mut values, vec![]);
    let (first, second, _) = two_number_frame(&ctx, &mut values, tab_key(false));
    assert!(first.has_focus(), "Tab enters the first numeric field");
    assert!(!second.has_focus());
    let (first, second, _) = two_number_frame(&ctx, &mut values, tab_key(false));
    assert!(!first.has_focus());
    assert!(second.has_focus(), "Tab advances to the next numeric field");
    two_number_frame(&ctx, &mut values, tab_key(true));
    let (first, second, _) = two_number_frame(&ctx, &mut values, vec![]);
    assert!(
        first.has_focus(),
        "Shift+Tab moves back to the prior numeric field"
    );
    assert!(!second.has_focus());
    assert_eq!(values, [0.25, 0.5]);
}

#[test]
fn shared_number_keyboard_edit_commits_on_tab_and_escape_keeps_focus_coherent() {
    let ctx = egui::Context::default();
    let mut values = [0.25, 0.5];
    two_number_frame(&ctx, &mut values, vec![]);
    two_number_frame(&ctx, &mut values, tab_key(false));
    let (first, _, _) = two_number_frame(&ctx, &mut values, vec![number_key(egui::Key::Enter)]);
    two_number_frame(&ctx, &mut values, vec![]);
    assert!(ctx.memory(|memory| memory.has_focus(first.id.with("edit"))));
    two_number_frame(&ctx, &mut values, vec![egui::Event::Text("0.75".into())]);
    assert_eq!(values[0], 0.25, "keyboard editing is staged before commit");
    let (first, second, _) = two_number_frame(&ctx, &mut values, tab_key(false));
    assert_eq!(values[0], 0.75, "Tab commits a valid edit");
    assert!(!first.has_focus());
    assert!(
        ctx.memory(|memory| memory.has_focus(second.id.with("edit"))),
        "Tab transfers focus after the next TextEdit is emitted"
    );
    // Subsequent frames retain focus in the neighboring number editor.
    two_number_frame(&ctx, &mut values, vec![]);
    let (_first, second, _) = two_number_frame(&ctx, &mut values, vec![]);
    assert!(
        ctx.memory(|memory| memory.has_focus(second.id.with("edit"))),
        "Tab commits and opens the next numeric field for immediate typing"
    );
    let second_state = egui::TextEdit::load_state(&ctx, second.id.with("edit"))
        .expect("next numeric field edit state");
    let selection = second_state
        .cursor
        .char_range()
        .expect("next field selection")
        .as_sorted_char_range();
    assert_eq!(selection.start.0, 0);
    assert_eq!(selection.end.0, "0.5".chars().count());

    // Shift+Tab from the second editor commits it and opens the previous field
    // with its complete value selected as well.
    two_number_frame(&ctx, &mut values, vec![egui::Event::Text("0.625".into())]);
    let (_first, second, _) = two_number_frame(&ctx, &mut values, tab_key(true));
    assert_eq!(values[1], 0.625, "Shift+Tab commits the current edit");
    assert!(!second.has_focus());
    two_number_frame(&ctx, &mut values, vec![]);
    let (first, _second, _) = two_number_frame(&ctx, &mut values, vec![]);
    assert!(ctx.memory(|memory| memory.has_focus(first.id.with("edit"))));
    let first_state = egui::TextEdit::load_state(&ctx, first.id.with("edit"))
        .expect("previous numeric field edit state");
    let selection = first_state
        .cursor
        .char_range()
        .expect("previous field selection")
        .as_sorted_char_range();
    assert_eq!(selection.start.0, 0);
    assert_eq!(selection.end.0, "0.75".chars().count());

    // In a fresh form, type and cancel without affecting the stored value.
    let ctx = egui::Context::default();
    values[0] = 0.75;
    two_number_frame(&ctx, &mut values, vec![]);
    two_number_frame(&ctx, &mut values, tab_key(false));
    let (first, _, _) = two_number_frame(&ctx, &mut values, vec![number_key(egui::Key::Enter)]);
    two_number_frame(&ctx, &mut values, vec![]);
    assert!(ctx.memory(|memory| memory.has_focus(first.id.with("edit"))));
    two_number_frame(&ctx, &mut values, vec![egui::Event::Text("0.9".into())]);
    two_number_frame(&ctx, &mut values, vec![number_key(egui::Key::Escape)]);
    assert_eq!(values[0], 0.75);
    let (first, _, _) = two_number_frame(&ctx, &mut values, vec![]);
    assert!(
        first.has_focus(),
        "Escape returns focus to the compact field"
    );
    assert!(!ctx.memory(|memory| memory.has_focus(first.id.with("edit"))));
}

#[test]
fn shared_number_space_opens_editor_and_focused_scrub_stays_numeric() {
    let ctx = egui::Context::default();
    let mut studio = studio();
    let mut values = [0.25, 0.5];
    two_number_frame(&ctx, &mut values, vec![]);
    let (first, _, _) = two_number_frame(&ctx, &mut values, tab_key(false));
    assert!(first.has_focus());
    let (_, _, _) = two_number_frame(&ctx, &mut values, vec![number_key(egui::Key::Space)]);
    let (first, _, _) = two_number_frame(&ctx, &mut values, vec![]);
    assert!(ctx.memory(|memory| memory.has_focus(first.id.with("edit"))));
    assert_eq!(
        values,
        [0.25, 0.5],
        "opening the field does not edit its value"
    );
    studio.timeline_playback_shortcut(&ctx);
    assert!(
        !studio.playing,
        "Space on an editing numeric control does not start playback"
    );

    // Escape returns to the display widget; pointer movement then scrubs
    // continuously without keeping a text editor active.
    two_number_frame(&ctx, &mut values, vec![number_key(egui::Key::Escape)]);
    let (first, _, _) = two_number_frame(&ctx, &mut values, vec![]);
    let start = first.rect.center();
    two_number_frame(
        &ctx,
        &mut values,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    two_number_frame(
        &ctx,
        &mut values,
        vec![egui::Event::PointerMoved(start + egui::vec2(20.0, 0.0))],
    );
    assert!((values[0]-0.35).abs()<1e-9, "20px scrubbing remains live without saturating the normalized range");
    assert!(!ctx.memory(|memory| memory.has_focus(first.id.with("edit"))));
}

#[test]
fn focused_general_text_edit_uses_white_border() {
    let ctx = egui::Context::default();
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.style_mut_of(egui::Theme::Dark, icons::apply_text_edit_focus_visual);
    let mut value = String::from("effect name");
    let mut draw = |events: Vec<egui::Event>| {
        let mut response = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320., 100.),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    response = Some(ui.text_edit_singleline(&mut value));
                });
            },
        );
        let response = response.unwrap();
        output.textures_delta.clear();
        (response, std::mem::take(&mut output.shapes))
    };
    let (initial, _) = draw(vec![]);
    let point = initial.rect.center();
    draw(vec![
        egui::Event::PointerMoved(point),
        button(point, true, false),
    ]);
    draw(vec![button(point, false, false)]);
    let (focused, shapes) = draw(vec![]);
    assert!(focused.has_focus());
    assert!(shapes.iter().any(|shape| match &shape.shape {
        egui::Shape::Rect(rect) => rect.stroke.color == Color32::WHITE && rect.stroke.width > 0.0,
        _ => false,
    }));
}

#[test]
fn focused_text_copy_cut_paste_does_not_touch_selected_effect_keys() {
    let mut s = fixture_effects();
    let layer_id = s.selected.clone();
    let mut doc = s.session.snapshot().document;
    let effect = &mut doc
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap()
        .effects[0];
    effect.animation.insert(
        "amount".into(),
        aetherflow_headless::document::Track {
            property: "amount".into(),
            interpolation: "linear".into(),
            keys: vec![aetherflow_headless::document::Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!(0.25),
                tangents: None,
            }],
        },
    );
    s.replace_project(doc);
    s.select_effect_key(
        &layer_id,
        0,
        "amount",
        Time::new(0, 1).unwrap(),
        egui::Modifiers::default(),
    );
    assert!(s.copy_keyframes());
    let clipboard_ready = s.authoring.key_clipboard.is_some();
    let selected_keys = s.authoring.selected_keys.clone();
    let document_before = s.session.snapshot().document;

    let ctx = egui::Context::default();
    let mut value = String::from("effect key text");
    let mut frame = |events: Vec<egui::Event>, shortcut: Option<&str>| {
        let mut response = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320., 100.),
                )),
                events,
                ..Default::default()
            },
            |root| {
                if let Some(shortcut) = shortcut {
                    s.dispatch(shortcut, &ctx);
                }
                egui::CentralPanel::default().show(root, |ui| {
                    response = Some(ui.text_edit_singleline(&mut value));
                });
            },
        );
        let response = response.unwrap();
        output.textures_delta.clear();
        (response, output, value.clone())
    };

    let (initial, _, _) = frame(vec![], None);
    let point = initial.rect.center();
    frame(
        vec![egui::Event::PointerMoved(point), button(point, true, false)],
        None,
    );
    frame(vec![button(point, false, false)], None);
    assert!(frame(vec![], None).0.has_focus());

    // Menu-dispatched Copy and Cut must become egui text-edit events while a
    // text field owns focus, even with effect keys selected in the timeline.
    frame(vec![], Some("copy"));
    frame(
        vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                command: true,
                mac_cmd: cfg!(target_os = "macos"),
                ..Default::default()
            },
        }],
        None,
    );
    let cut_text = frame(vec![], Some("cut")).2;
    assert!(
        cut_text.is_empty(),
        "Event::Cut should be handled by the focused edit"
    );

    // Paste arrives as egui's native text event; it must not paste the effect
    // key clipboard into the composition.
    let pasted_text = frame(vec![egui::Event::Paste("pasted text".into())], None).2;
    assert_eq!(pasted_text, "pasted text");
    assert!(clipboard_ready && s.authoring.key_clipboard.is_some());
    assert_eq!(s.authoring.selected_keys, selected_keys);
    assert_eq!(s.session.snapshot().document, document_before);
}

#[test]
fn effect_numeric_drag_and_typed_commit_each_undo_as_one_action() {
    let mut s = fixture_effects();
    let selected = s.selected.clone();
    let doc = s.session.snapshot().document;
    let layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == selected)
        .unwrap();
    let original = layer.effects[0].amount;
    let original_history = s.session.history().current;
    s.history_user_phase = true;
    s.history_gesture = Some(987_654);
    let ctx = egui::Context::default();
    let (field, _) = draw_single_effect_parameters(&mut s, &ctx, vec![]);
    let start = field.center();
    draw_single_effect_parameters(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    draw_single_effect_parameters(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(start + egui::vec2(20.0, 0.0))],
    );
    assert_eq!(
        s.session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == selected)
            .unwrap()
            .effects[0]
            .amount,
        original + 2.0
    );
    draw_single_effect_parameters(
        &mut s,
        &ctx,
        vec![button(start + egui::vec2(20.0, 0.0), false, false)],
    );
    assert_eq!(s.session.history().current, original_history + 1);
    s.history(false);
    assert_eq!(
        s.session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == selected)
            .unwrap()
            .effects[0]
            .amount,
        original
    );

    let (field, focus_target) = draw_single_effect_parameters(&mut s, &ctx, vec![]);
    let p = field.center();
    draw_single_effect_parameters(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(p), button(p, true, false)],
    );
    draw_single_effect_parameters(&mut s, &ctx, vec![button(p, false, false)]);
    draw_single_effect_parameters(&mut s, &ctx, vec![]);
    draw_single_effect_parameters(&mut s, &ctx, vec![egui::Event::Text("0.75".into())]);
    assert_eq!(
        s.session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == selected)
            .unwrap()
            .effects[0]
            .amount,
        original
    );
    let outside = focus_target.center();
    draw_single_effect_parameters(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(outside),
            button(outside, true, false),
        ],
    );
    draw_single_effect_parameters(&mut s, &ctx, vec![button(outside, false, false)]);
    let committed = s
        .session
        .snapshot()
        .document
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == selected)
        .unwrap()
        .effects[0]
        .amount;
    assert_eq!(committed, 0.75);
    assert_eq!(s.session.history().current, original_history + 1);
    s.history(false);
    assert_eq!(
        s.session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == selected)
            .unwrap()
            .effects[0]
            .amount,
        original
    );
}

#[test]
fn effect_modules_keep_numeric_fields_reachable_at_narrow_and_wide_widths() {
    let mut s = fixture_effects();
    let ctx = egui::Context::default();
    for width in [180.0, 720.0] {
        let fields = effect_number_rects(&mut s, &ctx, width);
        assert_eq!(
            fields.len(),
            3,
            "each expanded module exposes one amount field at width {width}"
        );
        assert!(
            fields
                .iter()
                .all(|rect| rect.left() >= 0.0 && rect.right() <= width),
            "numeric fields overflow width {width}: {fields:?}"
        );
        assert!(fields
            .iter()
            .all(|rect| rect.width() <= 88.0 && rect.width() >= 24.0));
    }
    let history_before_collapse = s.session.history().current;
    let layer_id = s.selected.clone();
    s.authoring
        .effect_closed
        .entry(layer_id.clone())
        .or_default()
        .insert(1);
    assert!(s
        .authoring
        .effect_closed
        .get(&layer_id)
        .unwrap()
        .contains(&1));
    assert_eq!(
        s.layer().unwrap().effects.len(),
        3,
        "module collapse is presentation state only"
    );
    assert_eq!(effect_number_rects(&mut s, &ctx, 180.0).len(), 2);
    s.authoring
        .effect_closed
        .get_mut(&layer_id)
        .unwrap()
        .remove(&1);
    assert_eq!(effect_number_rects(&mut s, &ctx, 180.0).len(), 3);
    assert_eq!(s.session.history().current, history_before_collapse);
}

#[test]
fn shared_number_drag_then_click_selects_value_and_shows_focus_border() {
    let ctx = egui::Context::default();
    let mut value = 0.0_f64;
    let (initial, _) = number_frame(&ctx, &mut value, vec![]);
    let start = initial.rect.center();
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(start + egui::vec2(10.0, 0.0))],
    );
    number_frame(
        &ctx,
        &mut value,
        vec![button(start + egui::vec2(10.0, 0.0), false, false)],
    );
    assert_eq!(value, 1.0);

    // A new single click after scrubbing opens the exact current value for
    // editing and selects it instead of continuing the prior drag gesture.
    number_frame(
        &ctx,
        &mut value,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    number_frame(&ctx, &mut value, vec![button(start, false, false)]);
    let (focused, output) = number_frame(&ctx, &mut value, vec![]);
    assert!(ctx.memory(|memory| memory.has_focus(focused.id.with("edit"))));
    let state = egui::TextEdit::load_state(&ctx, focused.id.with("edit")).unwrap();
    let selection = state.cursor.char_range().unwrap().as_sorted_char_range();
    assert_eq!(selection.start.0, 0);
    assert_eq!(selection.end.0, "1".len());
    assert!(output.shapes.iter().any(|shape| match &shape.shape {
        egui::Shape::Rect(rect) => {
            rect.stroke.color == Color32::WHITE && rect.stroke.width > 0.0
        }
        _ => false,
    }));
    assert_eq!(value, 1.0);
}

#[test]
fn curves_tracker_and_roto_controls_fit_narrow_and_wide_modules() {
    let mut s = fixture_effect_kinds(&["curves", "camera_tracker", "roto_brush"]);
    assert_eq!(s.layer().unwrap().effects.len(), 3);
    let ctx = egui::Context::default();
    for width in [180.0, 720.0] {
        let fields = effect_number_rects(&mut s, &ctx, width);
        assert!(
            fields.len() >= 4,
            "special effects expose their number fields: {} at width {width}",
            fields.len()
        );
        assert!(
            fields
                .iter()
                .all(|rect| rect.left() >= 0.0 && rect.right() <= width),
            "numeric fields overflow width {width}: {fields:?}"
        );
        assert!(fields
            .iter()
            .all(|rect| rect.width() <= 88.0 && rect.width() >= 24.0));
    }
}

fn click_effect_control(s: &mut Studio, ctx: &egui::Context, point: egui::Pos2, shift: bool) {
    draw_effects(
        s,
        ctx,
        vec![egui::Event::PointerMoved(point), button(point, true, shift)],
    );
    draw_effects(s, ctx, vec![button(point, false, shift)]);
}

fn click_effect_disclosure(s: &mut Studio, ctx: &egui::Context, title: &str, open: bool) {
    let id = egui::Id::new(("effect-disclosure-test", title, open));
    ctx.data_mut(|data| data.remove::<egui::Pos2>(id));
    let mut output = ctx.run_ui(Default::default(), |ui| s.effects_controls(ui));
    output.textures_delta.clear();
    let point = ctx
        .data(|data| data.get_temp::<egui::Pos2>(id))
        .unwrap_or_else(|| panic!("missing disclosure for {title}"));
    for pressed in [true, false] {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(point),
                    button(point, pressed, false),
                ],
                ..Default::default()
            },
            |ui| s.effects_controls(ui),
        );
        output.textures_delta.clear();
    }
}

#[test]
fn effect_module_disclosure_is_independent_of_selection_and_document_history() {
    let mut s = fixture_effects();
    let ctx = egui::Context::default();
    let layer_id = s.selected.clone();
    let history = s.session.history().current;
    let document = s.session.snapshot().document;

    let invert = draw_effects(&mut s, &ctx, vec![])["Invert"];
    click_effect_control(&mut s, &ctx, invert, false);
    let gray = draw_effects(&mut s, &ctx, vec![])["Grayscale"];
    click_effect_control(&mut s, &ctx, gray, true);
    assert_eq!(s.authoring.effect_selection, [1, 2].into_iter().collect());
    assert_eq!(effect_number_rects(&mut s, &ctx, 360.0).len(), 3);

    for title in ["Invert", "Grayscale"] {
        click_effect_disclosure(&mut s, &ctx, title, true);
    }
    assert_eq!(effect_number_rects(&mut s, &ctx, 360.0).len(), 1);
    assert_eq!(
        s.authoring.effect_closed.get(&layer_id),
        Some(&[1, 2].into_iter().collect())
    );
    assert_eq!(s.authoring.effect_selection, [1, 2].into_iter().collect());

    let invert = draw_effects(&mut s, &ctx, vec![])["Invert"];
    click_effect_control(&mut s, &ctx, invert, false);
    assert_eq!(effect_number_rects(&mut s, &ctx, 360.0).len(), 1);
    assert_eq!(s.authoring.effect_selection, [1].into_iter().collect());

    click_effect_disclosure(&mut s, &ctx, "Invert", false);
    assert_eq!(effect_number_rects(&mut s, &ctx, 180.0).len(), 2);
    assert_eq!(s.session.history().current, history);
    assert_eq!(s.session.snapshot().document, document);
}

#[test]
fn collapsed_effect_module_state_tracks_effect_reorder() {
    let mut s = fixture_effects();
    let ctx = egui::Context::default();
    let layer_id = s.selected.clone();
    click_effect_disclosure(&mut s, &ctx, "Invert", true);

    s.authoring.effect_selection = [1].into_iter().collect();
    s.reorder_effect_selection(0);
    assert_eq!(s.layer().unwrap().effects[0].kind, "invert");
    assert_eq!(
        s.authoring.effect_closed.get(&layer_id),
        Some(&[0].into_iter().collect())
    );
    assert_eq!(effect_number_rects(&mut s, &ctx, 360.0).len(), 2);
    s.history(false);
    assert_eq!(s.layer().unwrap().effects[0].kind, "exposure");
    assert_eq!(effect_number_rects(&mut s, &ctx, 360.0).len(), 2);
    assert_eq!(
        s.authoring.effect_closed.get(&layer_id),
        Some(&[1].into_iter().collect())
    );
}

#[test]
fn duplicate_identical_effect_collapse_follows_reorder_undo_and_redo() {
    let mut s = fixture_effects();
    let mut document = s.session.snapshot().document;
    let layer_id = s.selected.clone();
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let invert = layer.effects[1].clone();
    let exposure = layer.effects[0].clone();
    let grayscale = layer.effects[2].clone();
    layer.effects = vec![invert.clone(), exposure, invert, grayscale];
    s.replace_project(document);

    let ctx = egui::Context::default();
    draw_effects(&mut s, &ctx, vec![]);
    let before_reorder = s.session.history().current;
    s.authoring
        .effect_closed
        .insert(layer_id.clone(), [2].into_iter().collect());
    s.authoring.effect_selection = [2].into_iter().collect();
    s.reorder_effect_selection(0);
    assert_eq!(
        s.layer()
            .unwrap()
            .effects
            .iter()
            .map(|effect| effect.kind.as_str())
            .collect::<Vec<_>>(),
        ["invert", "invert", "exposure", "grayscale"]
    );
    assert_eq!(
        s.authoring.effect_closed.get(&layer_id),
        Some(&[0].into_iter().collect())
    );
    assert_eq!(s.authoring.effect_selection, [0].into_iter().collect());
    assert_eq!(s.session.history().current, before_reorder + 1);

    s.history(false);
    draw_effects(&mut s, &ctx, vec![]);
    assert_eq!(
        s.authoring.effect_closed.get(&layer_id),
        Some(&[2].into_iter().collect())
    );
    assert_eq!(s.authoring.effect_selection, [2].into_iter().collect());
    s.history(true);
    draw_effects(&mut s, &ctx, vec![]);
    assert_eq!(
        s.authoring.effect_closed.get(&layer_id),
        Some(&[0].into_iter().collect())
    );
    assert_eq!(s.authoring.effect_selection, [0].into_iter().collect());
}

#[test]
fn deleting_collapsed_effect_then_undo_restores_its_selection_and_state() {
    let mut s = fixture_effect_kinds(&["exposure", "invert", "invert"]);
    let ctx = egui::Context::default();
    let layer_id = s.selected.clone();
    draw_effects(&mut s, &ctx, vec![]);
    s.authoring
        .effect_closed
        .insert(layer_id.clone(), [2].into_iter().collect());
    s.authoring.effect_selection = [2].into_iter().collect();

    s.delete_selected_effects();
    assert_eq!(s.layer().unwrap().effects.len(), 2);
    assert!(s
        .layer()
        .unwrap()
        .effects
        .iter()
        .all(|effect| effect.id.is_some()));
    s.history(false);
    draw_effects(&mut s, &ctx, vec![]);

    assert_eq!(s.layer().unwrap().effects.len(), 3);
    assert!(s
        .layer()
        .unwrap()
        .effects
        .iter()
        .all(|effect| effect.id.is_none()));
    assert_eq!(
        s.authoring.effect_closed.get(&layer_id),
        Some(&[2].into_iter().collect())
    );
    assert_eq!(s.authoring.effect_selection, [2].into_iter().collect());
}

#[test]
fn no_op_effect_reorder_does_not_assign_legacy_ids_or_add_history() {
    let mut s = fixture_effects();
    let layer_id = s.selected.clone();
    let revision = s.session.revision();
    let history = s.session.history().current;
    assert!(s
        .layer()
        .unwrap()
        .effects
        .iter()
        .all(|effect| effect.id.is_none()));

    s.authoring.effect_selection = [0].into_iter().collect();
    // Insertion boundary 1 maps the selected first row back to index 0.
    s.reorder_effect_selection(1);

    assert_eq!(s.session.revision(), revision);
    assert_eq!(s.session.history().current, history);
    let snapshot = s.session.snapshot();
    let layer = snapshot
        .document
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    assert!(layer.effects.iter().all(|effect| effect.id.is_none()));
    assert!(!s
        .session
        .snapshot()
        .document
        .required_features
        .iter()
        .any(|feature| feature == "effect-identities.v1"));
}

#[test]
fn effect_names_shift_select_and_keyboard_delete_never_deletes_layer() {
    let mut s = fixture_effects();
    let ctx = egui::Context::default();
    draw_effects(&mut s, &ctx, vec![]);
    let first = draw_effects(&mut s, &ctx, vec![])["Exposure"];
    draw_effects(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(first), button(first, true, false)],
    );
    draw_effects(&mut s, &ctx, vec![button(first, false, false)]);
    // The title click intentionally collapses Exposure, so acquire the next
    // target from the updated layout before shift-selecting Invert.
    let second = draw_effects(&mut s, &ctx, vec![])["Invert"];
    draw_effects(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(second),
            button(second, true, true),
        ],
    );
    draw_effects(&mut s, &ctx, vec![button(second, false, true)]);
    assert_eq!(s.authoring.effect_selection, [0, 1].into_iter().collect());
    let count = s.session.snapshot().document.composition().layers.len();
    draw_effects(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(second),
            egui::Event::Key {
                key: egui::Key::Delete,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            },
        ],
    );
    assert_eq!(s.layer().unwrap().effects.len(), 1);
    assert_eq!(s.layer().unwrap().effects[0].kind, "grayscale");
    assert_eq!(
        s.session.snapshot().document.composition().layers.len(),
        count
    );
    s.history(false);
    assert_eq!(s.layer().unwrap().effects.len(), 3);
}
#[test]
fn dragging_selected_effect_names_reorders_one_undo_step() {
    let mut s = fixture_effects();
    let ctx = egui::Context::default();
    draw_effects(&mut s, &ctx, vec![]);
    let first = draw_effects(&mut s, &ctx, vec![])["Exposure"];
    draw_effects(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(first), button(first, true, false)],
    );
    draw_effects(&mut s, &ctx, vec![button(first, false, false)]);
    let second = draw_effects(&mut s, &ctx, vec![])["Invert"];
    draw_effects(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(second),
            button(second, true, true),
        ],
    );
    draw_effects(&mut s, &ctx, vec![button(second, false, true)]);
    let before = s.session.revision();
    let updated_names = draw_effects(&mut s, &ctx, vec![]);
    let a = updated_names["Exposure"];
    let last = updated_names["Grayscale"];
    let end = last + egui::vec2(0., 85.);
    draw_effects(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(a), button(a, true, false)],
    );
    draw_effects(&mut s, &ctx, vec![egui::Event::PointerMoved(end)]);
    draw_effects(&mut s, &ctx, vec![button(end, false, false)]);
    assert_eq!(
        s.layer()
            .unwrap()
            .effects
            .iter()
            .map(|e| e.kind.as_str())
            .collect::<Vec<_>>(),
        ["grayscale", "exposure", "invert"]
    );
    assert_eq!(s.session.revision(), before + 1);
    s.history(false);
    assert_eq!(s.layer().unwrap().effects[0].kind, "exposure");
}
#[test]
fn motion_switch_targets_only_clicked_layer_and_arms_preview() {
    let mut s = studio();
    let d = s.session.snapshot().document;
    let ids = d.composition().layer_order.clone();
    s.ux.selected = ids.iter().cloned().collect();
    let ctx = egui::Context::default();
    let draw = |s: &mut Studio, events| {
        let mut out=ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,850.))),
            events,..Default::default()
        },|root|{
            let d=s.session.snapshot().document;
            egui::CentralPanel::default().show(root,|ui|s.timeline_panel(ui,&ctx,&d));
        });
        out.textures_delta.clear();
    };
    draw(&mut s,vec![]);draw(&mut s,vec![]);
    let p=ctx.data(|data|data.get_temp::<Vec<super::timeline_columns::VisibilityRow>>(egui::Id::new("timeline-visible-paint-rows")))
        .unwrap().into_iter().find(|r|r.id==ids[0]&&r.column==super::timeline_columns::PaintColumn::MotionBlur)
        .expect("actual Timeline motion blur cell").rect.center();
    draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true,false)]);
    draw(&mut s,vec![button(p,false,false)]);
    let d = s.session.snapshot().document;
    assert!(d.composition().motion_blur.enabled);
    assert!(
        d.composition()
            .layers
            .iter()
            .find(|l| l.id == ids[0])
            .unwrap()
            .motion_blur
    );
    assert!(d
        .composition()
        .layers
        .iter()
        .filter(|l| l.id != ids[0])
        .all(|l| !l.motion_blur));
    s.toggle_layer_motion_blur(&ids[0]);
    assert!(
        !s.session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == ids[0])
            .unwrap()
            .motion_blur
    );
}

#[test]
fn ortho_object_pick_and_axis_drag_move_3d_values_with_one_undo() {
    let mut s = studio();
    let mut d = editor::blank();
    let c = d.composition_mut();
    c.width = 640;
    c.height = 360;
    c.layers.truncate(1);
    c.layer_order = vec![c.layers[0].id.clone()];
    let id = c.layers[0].id.clone();
    let l = &mut c.layers[0];
    l.source = None;
    l.size = [140., 100.];
    l.position = [120., 120.];
    l.tracks.clear();
    let d = aetherflow_headless::scene3d::toggle(&d, std::slice::from_ref(&id), true).unwrap();
    let (d, camera) = aetherflow_headless::scene3d::add_camera(&d).unwrap();
    s.session = Session::new(d).unwrap();
    s.select_layer(&camera);
    s.sync_fields();
    let ctx = egui::Context::default();
    let draw = |s: &mut Studio, events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 700.),
                )),
                events,
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let d = s.session.snapshot().document;
                    s.four_views(ui, &ctx, &d);
                });
            },
        );
        out.textures_delta.clear();
    };
    draw(&mut s, vec![]);
    draw(&mut s, vec![]);
    let area = s.ux.viewer_rect.unwrap();
    let r = Rect::from_min_size(
        area.min + egui::vec2(area.width() * 0.5, 0.),
        area.size() * 0.5,
    )
    .shrink(2.);
    let content = Rect::from_min_max(r.min + egui::vec2(0., 24.), r.max - egui::vec2(0., 20.));
    let scale = (content.width() / 2000.).min(content.height() / 2000.);
    let pivot = content.center() + egui::vec2(120. - 320., 120. - 180.) * scale;
    let pick = pivot + egui::vec2(90., 70.) * scale;
    draw(
        &mut s,
        vec![egui::Event::PointerMoved(pick), button(pick, true, false)],
    );
    draw(&mut s, vec![button(pick, false, false)]);
    assert_eq!(s.selected, id);
    let start = pivot + egui::vec2(30., 0.);
    let end = start + egui::vec2(25., 0.);
    let revision = s.session.revision();
    draw(
        &mut s,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    draw(&mut s, vec![egui::Event::PointerMoved(end)]);
    draw(&mut s, vec![button(end, false, false)]);
    let l = s.layer().unwrap();
    let object = l.object_transform.unwrap();
    assert!((object.position[0] - (120. + 25. / scale as f64)).abs() < 0.01);
    assert_eq!(object.position[1], 120.);
    assert_eq!(l.position, [120., 120.]);
    assert_eq!(s.session.revision(), revision + 1);
    s.history(false);
    assert_eq!(
        s.layer().unwrap().object_transform.unwrap().position[0],
        120.
    );
}

fn views(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>) {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100., 700.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            // Production runs the Space hand input router before canvas
            // authoring. Preserve that ordering in this direct panel harness.
            let _=super::view_navigation::route_space_hand(ctx,s.ux.prefs.space_hand,false);
            egui::CentralPanel::default().show(root, |ui| {
                let d = s.session.snapshot().document;
                s.four_views(ui, ctx, &d);
            });
        },
    );
    out.textures_delta.clear();
}
fn key(key: egui::Key, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Default::default(),
    }
}
#[test]
fn four_view_wheel_focus_and_fit_are_independent() {
    let mut s = studio();
    let ctx = egui::Context::default();
    views(&mut s, &ctx, vec![]);
    views(&mut s, &ctx, vec![]);
    let before = s.session.revision();
    for view in 0..4 {
        let zooms = s.authoring.views.navigation.each_ref().map(|n| n.zoom);
        let p = s.authoring.views.navigation[view]
            .viewport
            .unwrap()
            .0
            .center();
        views(
            &mut s,
            &ctx,
            vec![
                egui::Event::PointerMoved(p),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., 80.),
                    modifiers: Default::default(),
                    phase: egui::TouchPhase::Move,
                },
            ],
        );
        assert!(s.authoring.views.navigation[view].zoom > zooms[view]);
        assert_eq!(s.authoring.views.focus, view);
        for (other, zoom) in zooms.iter().enumerate() {
            if other != view {
                assert_eq!(s.authoring.views.navigation[other].zoom, *zoom);
            }
        }
    }
    views(&mut s, &ctx, vec![key(egui::Key::F, true)]);
    assert_eq!(s.authoring.views.navigation[3].zoom, 1.);
    assert_eq!(s.session.revision(), before);
}
#[test]
fn space_drag_pans_only_hovered_view_without_editing_selection() {
    let mut s = studio();
    let ctx = egui::Context::default();
    views(&mut s, &ctx, vec![]);
    views(&mut s, &ctx, vec![]);
    let p = s.authoring.views.navigation[2].viewport.unwrap().0.center();
    let before = s.selected_ids();
    let revision = s.session.revision();
    views(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(p),
            key(egui::Key::Space, true),
            button(p, true, false),
        ],
    );
    views(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(p + egui::vec2(23., -9.))],
    );
    views(
        &mut s,
        &ctx,
        vec![
            button(p + egui::vec2(23., -9.), false, false),
            key(egui::Key::Space, false),
        ],
    );
    assert_eq!(s.authoring.views.navigation[2].pan, egui::vec2(23., -9.));
    for i in [0, 1, 3] {
        assert_eq!(s.authoring.views.navigation[i].pan, Vec2::ZERO);
    }
    assert_eq!(s.selected_ids(), before);
    assert_eq!(s.session.revision(), revision);
}
#[test]
fn visible_rotation_ring_edits_camera_and_undoes() {
    let mut s = studio();
    let (d, id) = aetherflow_headless::scene3d::add_camera(&s.session.snapshot().document).unwrap();
    s.session = Session::new(d).unwrap();
    s.select_layer(&id);
    s.authoring.views.rotate = true;
    let ctx = egui::Context::default();
    views(&mut s, &ctx, vec![]);
    views(&mut s, &ctx, vec![]);
    let p = s.authoring.views.navigation[1].viewport.unwrap().0.center() - egui::vec2(32., 0.);
    let revision = s.session.revision();
    views(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(p), button(p, true, false)],
    );
    views(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(p + egui::vec2(20., 0.))],
    );
    views(
        &mut s,
        &ctx,
        vec![button(p + egui::vec2(20., 0.), false, false)],
    );
    assert_eq!(
        s.layer().unwrap().object_transform.unwrap().rotation,
        [0., 0., 10.]
    );
    assert_eq!(s.session.revision(), revision + 1);
    s.history(false);
    assert_eq!(
        s.layer().unwrap().object_transform.unwrap().rotation,
        [0.; 3]
    );
}
#[test]
fn preview_transport_clamps_steps_and_is_a_window_panel() {
    let mut s = studio();
    let before = s.session.revision();
    s.frame = 5;
    s.transport_action(0, 96);
    assert_eq!(s.frame, 0);
    s.transport_action(1, 96);
    assert_eq!(s.frame, 0);
    s.transport_action(2, 96);
    assert!(s.playing);
    assert!(matches!(
        s.cache_intent,
        preview::CacheIntent::SpaceFillAndPlay { .. }
    ));
    s.transport_action(3, 96);
    assert!(!s.playing);
    assert_eq!(s.frame, 1);
    s.transport_action(4, 96);
    s.transport_action(3, 96);
    assert_eq!(s.frame, 95);
    s.transport_action(1, 96);
    assert_eq!(s.frame, 94);
    assert_eq!(s.session.revision(), before);
    assert!(s
        .panel_visibility()
        .iter()
        .any(|(id, _, open)| id == "preview" && *open));
    s.toggle_authoring_panel("preview");
    assert!(s
        .panel_visibility()
        .iter()
        .any(|(id, _, open)| id == "preview" && !*open));
    s.toggle_authoring_panel("preview");
    s.dock_panel_edge("Preview", "right");
    assert_eq!(s.session.revision(), before);
}

#[test]
fn space_starts_on_cached_run_and_keeps_filling_from_the_frontier() {
    let mut s = studio();
    let snapshot = s.session.snapshot();
    s.preview_cache.scope = Some((snapshot.session_id, snapshot.revision));
    s.preview_cache.budget = 1024;
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(Default::default(), |ui| {
        for frame in 10..=30 {
            let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
            s.preview_cache.insert(
                frame,
                ui.ctx()
                    .load_texture(format!("space-fill-{frame}"), image, Default::default()),
            );
        }
    });
    output.textures_delta.clear();
    s.frame = 10;

    s.toggle_cache_then_play();

    assert!(s.playing);
    assert_eq!(
        s.cache_intent,
        preview::CacheIntent::SpaceFillAndPlay { first: 0, last: 95 }
    );
    assert!(s.preview_cache.get(10).is_some());
    assert!(s.preview_cache.get(30).is_some());
    assert!(s.preview_cache.get(31).is_none());
    assert_eq!(preview::ram_preview_step(30, 31, false), (30, true));
    assert_eq!(preview::ram_preview_step(30, 31, true), (31, false));
}

#[test]
fn starter_and_new_solids_are_project_items_and_creation_undoes_once() {
    let mut s = studio();
    let doc = s.session.snapshot().document;
    for l in &doc.composition().layers {
        assert!(doc
            .assets
            .iter()
            .any(|a| Some(&a.id) == l.source.as_ref() && a.name == l.name));
    }
    s.add();
    let next = s.session.snapshot().document;
    assert_eq!(next.assets.len(), doc.assets.len() + 1);
    assert!(s.layer().unwrap().source.is_some());
    s.history(false);
    assert_eq!(s.session.snapshot().document, doc);
}
#[test]
fn effect_clipboard_pastes_to_destination_without_changing_source_and_undoes() {
    let mut s = fixture_effects();
    let source = s.selected.clone();
    let mut doc = s.session.snapshot().document;
    let source_effect_ids = {
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == source)
            .unwrap();
        for (index, effect) in layer.effects.iter_mut().enumerate() {
            effect.id = Some(format!("effect-source-{index}"));
        }
        layer
            .effects
            .iter()
            .filter_map(|effect| effect.id.clone())
            .collect::<Vec<_>>()
    };
    editor::feature(&mut doc, "effect-identities.v1");
    s.replace_project(doc);
    s.authoring.effect_selection = [0, 2].into_iter().collect();
    s.ux.hover_panel = "Effects".into();
    s.copy_authoring_selection();
    let target = s
        .session
        .snapshot()
        .document
        .composition()
        .layers
        .iter()
        .find(|l| l.id != source)
        .unwrap()
        .id
        .clone();
    s.select_layer(&target);
    s.ux.hover_panel = "Timeline".into();
    let before = s.session.snapshot().document;
    s.paste_authoring_selection();
    assert_eq!(
        s.layer()
            .unwrap()
            .effects
            .iter()
            .map(|e| e.kind.as_str())
            .collect::<Vec<_>>(),
        ["exposure", "grayscale"]
    );
    let pasted_effects = s.layer().unwrap().effects.clone();
    let pasted_ids = pasted_effects
        .iter()
        .filter_map(|effect| effect.id.clone())
        .collect::<Vec<_>>();
    assert_eq!(pasted_ids.len(), 2);
    assert!(pasted_ids.iter().all(|id| !source_effect_ids.contains(id)));
    assert_eq!(
        s.session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == source)
            .unwrap()
            .effects
            .len(),
        3
    );
    assert_eq!(
        s.session
            .snapshot()
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == source)
            .unwrap()
            .effects
            .iter()
            .filter_map(|effect| effect.id.clone())
            .collect::<Vec<_>>(),
        source_effect_ids
    );
    s.history(false);
    assert_eq!(s.session.snapshot().document, before);
}
#[test]
fn inline_effect_keyboard_delete_never_deletes_layer() {
    let mut s = fixture_effects();
    let before = s.session.snapshot().document;
    s.ux.hover_panel = "Timeline".into();
    s.authoring.inline_effect_focus = true;
    s.authoring.effect_selection = [1].into_iter().collect();
    s.dispatch("copy", &egui::Context::default());
    assert_eq!(
        s.authoring.effect_clipboard.as_ref().unwrap()[0].kind,
        "invert"
    );
    s.dispatch("delete", &egui::Context::default());
    assert_eq!(
        s.session.snapshot().document.composition().layers.len(),
        before.composition().layers.len()
    );
    assert_eq!(s.layer().unwrap().effects.len(), 2);
}
#[test]
fn opening_layer_source_switches_item_view_without_changing_document() {
    let mut s = studio();
    let before = s.session.snapshot().document;
    let id = s.selected.clone();
    let source = s.layer().unwrap().source.unwrap();
    s.open_layer_source(&id);
    assert_eq!(s.project_selection, source);
    assert!(s.alpha.item_view);
    assert_eq!(s.session.snapshot().document, before);
}
fn draw_graph(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<egui::Pos2> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
        },
    );
    let sockets = out
        .shapes
        .iter()
        .filter_map(|x| {
            if let egui::Shape::Circle(c) = &x.shape {
                // Scene zoom transforms the rendered radius; identify sockets by
                // their dedicated fill color rather than assuming unit zoom.
                if c.fill == Color32::LIGHT_BLUE {
                    Some(c.center)
                } else {
                    None
                }
            } else {
                None
            }
        })
        .collect();
    out.textures_delta.clear();
    sockets
}
fn graph_layer_grips(
    s: &mut Studio,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<egui::Pos2> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
        },
    );
    let grips = out
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "⠿" => {
                Some(text.pos + egui::vec2(5., 8.))
            }
            _ => None,
        })
        .collect();
    out.textures_delta.clear();
    grips
}
fn composition_text_positions(
    s: &mut Studio,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> std::collections::BTreeMap<String, egui::Pos2> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
        },
    );
    let texts = out
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                text.pos + text.galley.size() * 0.5,
            )),
            _ => None,
        })
        .collect();
    out.textures_delta.clear();
    texts
}

fn composition_text_occurrences(s: &mut Studio, ctx: &egui::Context) -> Vec<(String, egui::Pos2)> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
        },
    );
    let texts = out
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                text.pos + text.galley.size() * 0.5,
            )),
            _ => None,
        })
        .collect();
    out.textures_delta.clear();
    texts
}

fn visible_composition_text_occurrences(
    s: &mut Studio,
    ctx: &egui::Context,
) -> Vec<(String, egui::Pos2, Rect)> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
        },
    );
    let texts = out
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                text.pos + text.galley.size() * 0.5,
                clipped.clip_rect,
            )),
            _ => None,
        })
        .filter(|(_, position, clip)| clip.contains(*position))
        .collect();
    out.textures_delta.clear();
    texts
}

fn composition_text_geometries(
    s: &mut Studio,
    ctx: &egui::Context,
) -> Vec<(String, egui::Pos2, egui::Vec2)> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
        },
    );
    let texts = out
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => {
                Some((text.galley.text().to_owned(), text.pos, text.galley.size()))
            }
            _ => None,
        })
        .collect();
    out.textures_delta.clear();
    texts
}

fn composition_port_circles(s: &mut Studio, ctx: &egui::Context) -> Vec<(egui::Pos2, Color32)> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
        },
    );
    let circles = out
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Circle(circle) => Some((circle.center, circle.fill)),
            _ => None,
        })
        .collect();
    out.textures_delta.clear();
    circles
}

fn composition_wire_colors(s: &mut Studio, ctx: &egui::Context) -> Vec<Color32> {
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
        },
    );
    let colors = out
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::LineSegment { stroke, .. } => Some(stroke.color),
            _ => None,
        })
        .collect();
    out.textures_delta.clear();
    colors
}

fn click_composition_position(s: &mut Studio, ctx: &egui::Context, position: egui::Pos2) {
    composition_text_positions(
        s,
        ctx,
        vec![
            egui::Event::PointerMoved(position),
            button(position, true, false),
        ],
    );
    composition_text_positions(s, ctx, vec![button(position, false, false)]);
}
fn composition_menu_frame(
    s: &mut Studio,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> std::collections::BTreeMap<String, egui::Pos2> {
    let modifiers = events
        .iter()
        .rev()
        .find_map(|event| match event {
            egui::Event::PointerButton { modifiers, .. } => Some(*modifiers),
            _ => None,
        })
        .unwrap_or_default();
    let mut events = events;
    events.insert(0, egui::Event::ModifiersChanged(modifiers));
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            s.app_shortcuts(ctx);
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
            s.timeline_playback_shortcut(ctx);
        },
    );
    let labels = out
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                text.pos + text.galley.size() * 0.5,
            )),
            _ => None,
        })
        .collect();
    out.textures_delta.clear();
    labels
}
fn click_composition_label(s: &mut Studio, ctx: &egui::Context, label: &str) {
    let labels=composition_text_positions(s,ctx,vec![]);
    let pos=if label=="Fit graph"{
        // The old text button is intentionally replaced by the standard
        // native Frame All icon. Exercise the actual icon response.
        ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("composition-native-frame-all-test")))
            .expect("visible composition Frame All icon").center()
    }else{*labels.get(label).unwrap_or_else(||panic!("missing composition UI label: {label}"))};
    composition_text_positions(
        s,
        ctx,
        vec![egui::Event::PointerMoved(pos), button(pos, true, false)],
    );
    composition_text_positions(s, ctx, vec![button(pos, false, false)]);
}

fn graph_button(pos: egui::Pos2, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    }
}

fn click_graph_node_with_modifiers(
    s: &mut Studio,
    ctx: &egui::Context,
    label: &str,
    modifiers: egui::Modifiers,
) {
    let pos = *composition_menu_frame(s, ctx, vec![])
        .get(label)
        .unwrap_or_else(|| panic!("missing graph node label: {label}"));
    composition_menu_frame(
        s,
        ctx,
        vec![
            egui::Event::PointerMoved(pos),
            graph_button(pos, true, modifiers),
        ],
    );
    composition_menu_frame(s, ctx, vec![graph_button(pos, false, modifiers)]);
    composition_menu_frame(s, ctx, vec![]);
}
fn search_composition_node(s: &mut Studio, ctx: &egui::Context, query: &str) {
    click_composition_label(s, ctx, "Add node");
    let search = composition_menu_frame(s, ctx, vec![])
        .get("Search nodes and categories")
        .copied()
        .expect("node search field");
    composition_menu_frame(
        s,
        ctx,
        vec![
            egui::Event::PointerMoved(search),
            button(search, true, false),
        ],
    );
    composition_menu_frame(s, ctx, vec![button(search, false, false)]);
    composition_menu_frame(s, ctx, vec![egui::Event::Text(query.into())]);
    composition_menu_frame(s, ctx, vec![]);
}
fn nested_composition_studio() -> (Studio, String, String, String) {
    use aetherflow_headless::node_graph as graph;
    let mut s = studio();
    let mut d = s.session.snapshot().document;
    let parent_id = d.composition().id.clone();
    let mut child = aetherflow_headless::editor::blank().composition().clone();
    child.id = aetherflow_headless::editor::unique_layer_id(&d);
    child.name = "Child Composition".into();
    let child_id = child.id.clone();
    d.compositions.push(child);
    let child_layer = aetherflow_headless::editor::unique_layer_id(&d);
    let child = d
        .compositions
        .iter_mut()
        .find(|composition| composition.id == child_id)
        .unwrap();
    child.layers[0].id = child_layer.clone();
    child.layer_order = vec![child_layer];
    aetherflow_headless::editor::feature(&mut d, "composition-instances.v1");
    let (layer_id, Command::ReplaceDocument { document }) =
        aetherflow_headless::editor::instance(&d, &child_id).unwrap()
    else {
        unreachable!()
    };
    d = document;
    let mut g = graph::Graph::default();
    let mut node = graph::new_node(&g, "source");
    node.layer = Some(layer_id.clone());
    let node_id = node.id.clone();
    g.nodes.push(node);
    graph::store(&mut d, &g);
    d.validate().unwrap();
    s.replace_project(d);
    (s, parent_id, child_id, node_id)
}
#[test]
fn dragging_graph_output_to_input_connects_and_undoes() {
    use aetherflow_headless::node_graph as graph;
    let mut s = studio();
    let mut d = s.session.snapshot().document;
    let mut g = graph::Graph::default();
    let mut source = graph::new_node(&g, "source");
    source.layer = Some(s.selected.clone());
    let source_id = source.id.clone();
    g.nodes.push(source);
    g.nodes.push(graph::new_node(&g, "output"));
    graph::store(&mut d, &g);
    s.replace_project(d);
    let before = s.session.snapshot().document;
    let ctx = egui::Context::default();
    draw_graph(&mut s, &ctx, vec![]);
    let ports = draw_graph(&mut s, &ctx, vec![]);
    assert_eq!(ports.len(), 2);
    let (a, b) = (ports[0], ports[1]);
    draw_graph(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(a), button(a, true, false)],
    );
    draw_graph(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(a + egui::vec2(20., 10.))],
    );
    draw_graph(&mut s, &ctx, vec![egui::Event::PointerMoved(b)]);
    draw_graph(&mut s, &ctx, vec![button(b, false, false)]);
    let g = graph::get(&s.session.snapshot().document).unwrap();
    assert_eq!(g.nodes[1].source, Some(source_id));
    s.history(false);
    assert_eq!(s.session.snapshot().document, before);
}

#[test]
fn composition_layer_drag_pointer_path_is_one_undo_and_rejects_cancel_or_stale_drop() {
    let mut s = studio();
    let ctx = egui::Context::default();
    let original = s
        .session
        .snapshot()
        .document
        .composition()
        .layer_order
        .clone();
    assert_eq!(original.len(), 2);
    let before_history = s.session.history();

    // UI rows are displayed front-to-back (reverse canonical order). Drag the
    // front row's grip below the second row, exercising press/move/release.
    let grips = graph_layer_grips(&mut s, &ctx, vec![]);
    assert_eq!(grips.len(), 2);
    let start = grips[0];
    let target = grips[1] + egui::vec2(0., 11.);
    graph_layer_grips(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    graph_layer_grips(&mut s, &ctx, vec![egui::Event::PointerMoved(target)]);
    graph_layer_grips(&mut s, &ctx, vec![button(target, false, false)]);
    let reordered = s
        .session
        .snapshot()
        .document
        .composition()
        .layer_order
        .clone();
    assert_ne!(reordered, original);
    assert_eq!(s.session.revision(), before_history.revision + 1);
    assert_eq!(s.session.history().current, before_history.current + 1);

    s.history(false);
    assert_eq!(
        s.session.snapshot().document.composition().layer_order,
        original
    );
    s.history(true);
    assert_eq!(
        s.session.snapshot().document.composition().layer_order,
        reordered
    );
    s.history(false);

    // Releasing outside the clipped list cancels without a document/history edit.
    let grips = graph_layer_grips(&mut s, &ctx, vec![]);
    let start = grips[0];
    let outside = egui::pos2(850., 580.);
    let revision = s.session.revision();
    let history = s.session.history().current;
    graph_layer_grips(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    graph_layer_grips(&mut s, &ctx, vec![egui::Event::PointerMoved(outside)]);
    graph_layer_grips(&mut s, &ctx, vec![button(outside, false, false)]);
    assert_eq!(s.session.revision(), revision);
    assert_eq!(s.session.history().current, history);

    // A revision change between drag start and release invalidates its payload.
    let grips = graph_layer_grips(&mut s, &ctx, vec![]);
    let start = grips[0];
    let target = grips[1] + egui::vec2(0., 11.);
    graph_layer_grips(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    graph_layer_grips(&mut s, &ctx, vec![egui::Event::PointerMoved(target)]);
    let fresh = s
        .session
        .snapshot()
        .document
        .composition()
        .layer_order
        .clone();
    let externally_reordered: Vec<_> = fresh.iter().rev().cloned().collect();
    s.apply(vec![Command::LayerOrder {
        value: externally_reordered.clone(),
    }]);
    let revision = s.session.revision();
    let history = s.session.history().current;
    graph_layer_grips(&mut s, &ctx, vec![button(target, false, false)]);
    assert_eq!(s.session.revision(), revision);
    assert_eq!(s.session.history().current, history);
    assert_eq!(
        s.session.snapshot().document.composition().layer_order,
        externally_reordered
    );
}

#[test]
fn object_input_opens_and_returns_from_nested_composition_and_adds_child_layer_atomically() {
    use aetherflow_headless::node_graph as graph;
    let (mut s, parent_id, child_id, node_id) = nested_composition_studio();
    let ctx = egui::Context::default();
    // Establish this active graph's selection-sync context, then explicitly
    // select its nested-composition Object Input.
    composition_text_positions(&mut s, &ctx, vec![]);
    s.authoring.nodes.graph_selected = Some(node_id);
    let history_before_navigation = s.session.history().current;
    click_composition_label(&mut s, &ctx, "Open source composition");
    assert_eq!(s.session.snapshot().document.composition().id, child_id);
    assert_eq!(s.session.history().current, history_before_navigation);

    // Adding an input creates one real child layer plus its Object Input in a
    // single undoable project replacement.
    let before = s.session.snapshot().document;
    let parent_order = before
        .compositions
        .iter()
        .find(|c| c.id == parent_id)
        .unwrap()
        .layer_order
        .clone();
    click_composition_label(&mut s, &ctx, "Add node");
    click_composition_label(&mut s, &ctx, "Project Item / Composition");
    click_composition_label(&mut s, &ctx, "Midnight background");
    let after_add = s.session.snapshot().document;
    let child = after_add
        .compositions
        .iter()
        .find(|c| c.id == child_id)
        .unwrap();
    assert_eq!(child.layers.len(), 2);
    assert_eq!(child.layer_order.len(), 2);
    let child_graph = graph::get(&after_add).unwrap();
    assert!(child_graph.nodes.iter().any(|node| {
        node.kind == "source"
            && node
                .layer
                .as_ref()
                .is_some_and(|id| child.layers.iter().any(|layer| &layer.id == id))
    }));
    assert_eq!(
        after_add
            .compositions
            .iter()
            .find(|c| c.id == parent_id)
            .unwrap()
            .layer_order,
        parent_order
    );
    assert_eq!(s.session.history().current, history_before_navigation + 1);
    s.history(false);
    assert_eq!(s.session.snapshot().document, before);
    s.history(true);
    assert_eq!(s.session.snapshot().document, after_add);

    // Reordering the child list affects only the child's canonical order.
    let grips = graph_layer_grips(&mut s, &ctx, vec![]);
    assert_eq!(grips.len(), 2);
    let start = grips[0];
    let target = grips[1] + egui::vec2(0., 11.);
    graph_layer_grips(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    graph_layer_grips(&mut s, &ctx, vec![egui::Event::PointerMoved(target)]);
    graph_layer_grips(&mut s, &ctx, vec![button(target, false, false)]);
    let reordered = s.session.snapshot().document;
    assert_ne!(
        reordered
            .compositions
            .iter()
            .find(|c| c.id == child_id)
            .unwrap()
            .layer_order,
        after_add
            .compositions
            .iter()
            .find(|c| c.id == child_id)
            .unwrap()
            .layer_order
    );
    assert_eq!(
        reordered
            .compositions
            .iter()
            .find(|c| c.id == parent_id)
            .unwrap()
            .layer_order,
        parent_order
    );
    click_composition_label(&mut s, &ctx, "Return to parent composition");
    assert_eq!(s.session.snapshot().document.composition().id, parent_id);
    assert_eq!(
        s.session.snapshot().document.composition().layer_order,
        parent_order
    );
}

#[test]
fn nested_object_input_inline_stack_edits_shared_source_without_rewiring_parent() {
    use aetherflow_headless::node_graph as graph;
    let (mut s, parent_id, child_id, node_id) = nested_composition_studio();
    let mut doc = s.session.snapshot().document;
    let mut candidate = aetherflow_headless::editor::blank().composition().clone();
    candidate.id = "inline-menu-candidate".into();
    candidate.name = "Candidate composition".into();
    candidate.layers[0].id = "inline-menu-candidate-layer".into();
    candidate.layer_order = vec!["inline-menu-candidate-layer".into()];
    doc.compositions.push(candidate);

    // Make the referenced child graph custom so the UI must preserve its
    // wiring and explain that the new Object Input is initially unconnected.
    let child_layer = doc
        .compositions
        .iter()
        .find(|c| c.id == child_id)
        .unwrap()
        .layers[0]
        .id
        .clone();
    let mut child_graph = graph::Graph {
        enabled: true,
        nodes: vec![],
    };
    let mut input = graph::new_node(&child_graph, "source");
    input.layer = Some(child_layer);
    let input_id = input.id.clone();
    child_graph.nodes.push(input);
    let mut output = graph::new_node(&child_graph, "output");
    output.source = Some(input_id);
    child_graph.nodes.push(output);
    graph::store_for_composition(&mut doc, &child_id, &child_graph);
    s.replace_project(doc);
    let ctx = egui::Context::default();
    composition_text_positions(&mut s, &ctx, vec![]);
    s.authoring.nodes.graph_selected = Some(node_id.clone());

    let before = s.session.snapshot().document;
    let parent_order = before
        .compositions
        .iter()
        .find(|c| c.id == parent_id)
        .unwrap()
        .layer_order
        .clone();
    let child_order = before
        .compositions
        .iter()
        .find(|c| c.id == child_id)
        .unwrap()
        .layer_order
        .clone();
    let parent_graph = graph::get_for_composition(&before, &parent_id).unwrap();
    let revision = s.session.revision();
    let history = s.session.history().current;
    assert!(composition_text_positions(&mut s, &ctx, vec![])
        .keys()
        .any(|text| text.contains("added Object Inputs stay unconnected")));

    click_composition_label(&mut s, &ctx, "Add layer input to source composition");
    click_composition_label(&mut s, &ctx, "Composition");
    click_composition_label(&mut s, &ctx, "Candidate composition");
    let after_add = s.session.snapshot().document;
    assert_eq!(after_add.composition().id, parent_id);
    assert_eq!(
        s.authoring.nodes.graph_selected.as_deref(),
        Some(node_id.as_str())
    );
    assert_eq!(s.session.revision(), revision + 1);
    assert_eq!(s.session.history().current, history + 1);
    assert_eq!(after_add.compositions.len(), before.compositions.len());
    assert_eq!(
        after_add
            .compositions
            .iter()
            .find(|c| c.id == parent_id)
            .unwrap()
            .layer_order,
        parent_order
    );
    assert_eq!(
        after_add
            .compositions
            .iter()
            .find(|c| c.id == child_id)
            .unwrap()
            .layer_order
            .len(),
        child_order.len() + 1
    );
    let parent_graph_after = graph::get_for_composition(&after_add, &parent_id).unwrap();
    assert_eq!(parent_graph_after, parent_graph);
    let child_graph_after = graph::get_for_composition(&after_add, &child_id).unwrap();
    for old in &child_graph.nodes {
        assert!(child_graph_after.nodes.contains(old));
    }
    let new_input = child_graph_after
        .nodes
        .iter()
        .find(|node| {
            node.kind == "source"
                && node.layer.as_ref().is_some_and(|id| {
                    after_add
                        .compositions
                        .iter()
                        .find(|c| c.id == child_id)
                        .unwrap()
                        .layers
                        .iter()
                        .any(|layer| {
                            &layer.id == id
                                && layer.source.as_deref() == Some("inline-menu-candidate")
                        })
                })
        })
        .expect("new source layer input");
    assert!(new_input.source.is_none() && new_input.secondary.is_none());

    // The second stack belongs to the referenced composition. Its grip rows
    // are below the source-composition heading; the parent's timeline rows
    // remain untouched by this drag.
    let heading = composition_text_positions(&mut s, &ctx, vec![])
        .into_iter()
        .find(|(text, _)| text.starts_with("Source composition ·"))
        .expect("source composition heading")
        .1;
    let grips = graph_layer_grips(&mut s, &ctx, vec![]);
    let child_grips: Vec<_> = grips
        .into_iter()
        .filter(|point| point.y > heading.y)
        .collect();
    assert_eq!(child_grips.len(), child_order.len() + 1);
    let start = child_grips[0];
    let target = child_grips[1] + egui::vec2(0., 11.);
    graph_layer_grips(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    graph_layer_grips(&mut s, &ctx, vec![egui::Event::PointerMoved(target)]);
    graph_layer_grips(&mut s, &ctx, vec![button(target, false, false)]);
    let reordered = s.session.snapshot().document;
    assert_ne!(
        reordered
            .compositions
            .iter()
            .find(|c| c.id == child_id)
            .unwrap()
            .layer_order,
        after_add
            .compositions
            .iter()
            .find(|c| c.id == child_id)
            .unwrap()
            .layer_order
    );
    assert_eq!(
        reordered
            .compositions
            .iter()
            .find(|c| c.id == parent_id)
            .unwrap()
            .layer_order,
        parent_order
    );
    assert_eq!(s.session.revision(), revision + 2);
    assert_eq!(s.session.history().current, history + 2);
    s.history(false);
    assert_eq!(s.session.snapshot().document, after_add);
    s.history(false);
    assert_eq!(s.session.snapshot().document, before);
}

#[test]
fn nested_object_input_inline_drag_is_discarded_after_parent_rebind() {
    use aetherflow_headless::node_graph as graph;
    let (mut s, parent_id, child_id, node_id) = nested_composition_studio();
    let mut doc = s.session.snapshot().document;
    let mut alternative = aetherflow_headless::editor::blank().composition().clone();
    alternative.id = "rebind-alternative-source".into();
    alternative.name = "Alternative source".into();
    alternative.layers[0].id = "rebind-alternative-layer".into();
    alternative.layer_order = vec!["rebind-alternative-layer".into()];
    doc.compositions.push(alternative);
    s.replace_project(doc);
    let ctx = egui::Context::default();
    composition_text_positions(&mut s, &ctx, vec![]);
    s.authoring.nodes.graph_selected = Some(node_id.clone());

    let heading = composition_text_positions(&mut s, &ctx, vec![])
        .into_iter()
        .find(|(text, _)| text.starts_with("Source composition ·"))
        .expect("source composition heading")
        .1;
    let grips: Vec<_> = graph_layer_grips(&mut s, &ctx, vec![])
        .into_iter()
        .filter(|point| point.y > heading.y)
        .collect();
    assert_eq!(grips.len(), 1);
    let start = grips[0];
    let drop = start + egui::vec2(0., 18.);
    graph_layer_grips(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(start), button(start, true, false)],
    );
    graph_layer_grips(&mut s, &ctx, vec![egui::Event::PointerMoved(drop)]);

    // Rebind the parent Object Input while the child-stack drag is in flight.
    // The session revision and binding captured by the drag are now stale.
    let snapshot = s.session.snapshot();
    let (replacement_layer, Command::ReplaceDocument { mut document }) =
        aetherflow_headless::editor::instance(&snapshot.document, "rebind-alternative-source")
            .unwrap()
    else {
        unreachable!()
    };
    let mut parent_graph = graph::get_for_composition(&document, &parent_id).unwrap();
    parent_graph
        .nodes
        .iter_mut()
        .find(|node| node.id == node_id)
        .unwrap()
        .layer = Some(replacement_layer);
    graph::store_for_composition(&mut document, &parent_id, &parent_graph);
    s.session
        .apply(snapshot.revision, &[Command::ReplaceDocument { document }])
        .unwrap();
    let before_release = s.session.snapshot();
    let revision = before_release.revision;
    let history = s.session.history().current;
    graph_layer_grips(&mut s, &ctx, vec![button(drop, false, false)]);
    let after_release = s.session.snapshot();
    assert_eq!(after_release.revision, revision);
    assert_eq!(s.session.history().current, history);
    assert_eq!(
        after_release
            .document
            .compositions
            .iter()
            .find(|c| c.id == child_id)
            .unwrap()
            .layer_order,
        before_release
            .document
            .compositions
            .iter()
            .find(|c| c.id == child_id)
            .unwrap()
            .layer_order
    );
}

#[test]
fn add_node_search_is_category_aware_click_only_and_resets_after_escape() {
    use aetherflow_headless::node_graph as graph;
    let mut s = studio();
    let ctx = egui::Context::default();
    composition_text_positions(&mut s, &ctx, vec![]);
    let before = s.session.snapshot().document;
    let revision = s.session.revision();
    let history = s.session.history().current;

    click_composition_label(&mut s, &ctx, "Add node");
    let search = composition_menu_frame(&mut s, &ctx, vec![])
        .get("Search nodes and categories")
        .copied()
        .expect("node search field");
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(search),
            button(search, true, false),
        ],
    );
    composition_menu_frame(&mut s, &ctx, vec![button(search, false, false)]);
    composition_menu_frame(&mut s, &ctx, vec![egui::Event::Text("matte".into())]);
    let results = composition_menu_frame(&mut s, &ctx, vec![]);
    assert!(results.contains_key("Compositing"));
    assert!(results.contains_key("Matte Layer"));
    assert!(!results.contains_key("Composite"));
    assert!(results.contains_key("Effects"));
    assert!(results
        .keys()
        .any(|label| label.starts_with("Matte Choker")));
    assert!(!results.keys().any(|label| label.starts_with("Film Burn")));

    // Text focus consumes application shortcuts and Enter does not implicitly
    // add the highlighted/first row; insertion requires clicking a result.
    s.ux.hover_panel = "Timeline".into();
    let key = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    s.authoring.selected_keys.insert(key_selection::key_id(
        &s.selected,
        "opacity",
        aetherflow_headless::document::Time::new(0, 1).unwrap(),
    ));
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![key(egui::Key::Space), key(egui::Key::Delete)],
    );
    assert!(!s.playing);
    assert_eq!(s.authoring.selected_keys.len(), 1);
    composition_menu_frame(&mut s, &ctx, vec![key(egui::Key::Enter)]);
    assert_eq!(s.session.snapshot().document, before);
    assert_eq!(s.session.revision(), revision);
    assert_eq!(s.session.history().current, history);

    click_composition_label(&mut s, &ctx, "Matte Layer");
    let inserted = s.session.snapshot().document;
    assert!(graph::get(&inserted)
        .unwrap()
        .nodes
        .iter()
        .any(|node| node.kind == "matte"));
    assert_eq!(s.session.revision(), revision + 1);
    assert_eq!(s.session.history().current, history + 1);
    let after_insert_revision = s.session.revision();
    composition_menu_frame(&mut s, &ctx, vec![]);
    assert_eq!(
        s.session.revision(),
        after_insert_revision,
        "selection must not reapply on later frames"
    );

    click_composition_label(&mut s, &ctx, "Add node");
    let search = composition_menu_frame(&mut s, &ctx, vec![])
        .get("Search nodes and categories")
        .copied()
        .expect("reopened node search");
    assert!(search.x.is_finite());
    let inserted_revision = s.session.revision();
    let inserted_history = s.session.history().current;
    composition_menu_frame(&mut s, &ctx, vec![key(egui::Key::Escape)]);
    assert_eq!(s.session.snapshot().document, inserted);
    assert_eq!(s.session.revision(), inserted_revision);
    assert_eq!(s.session.history().current, inserted_history);

    click_composition_label(&mut s, &ctx, "Add node");
    let reopened = composition_menu_frame(&mut s, &ctx, vec![]);
    assert!(
        reopened.contains_key("Search nodes and categories"),
        "reopened: {:?}",
        reopened.keys().collect::<Vec<_>>()
    );
    let revision_before_escape = s.session.revision();
    composition_menu_frame(&mut s, &ctx, vec![key(egui::Key::Escape)]);
    assert_eq!(s.session.revision(), revision_before_escape);

    s.history(false);
    assert_eq!(s.session.snapshot().document, before);
}

#[test]
fn add_node_menu_keeps_output_singleton_and_disables_nonimage_object_inputs() {
    use aetherflow_headless::{
        document::{Camera, ObjectTransform, ProjectItem},
        node_graph as graph,
    };
    let mut s = studio();
    let ctx = egui::Context::default();
    composition_text_positions(&mut s, &ctx, vec![]);
    let initial_revision = s.session.revision();
    search_composition_node(&mut s, &ctx, "output");
    click_composition_label(&mut s, &ctx, "Viewer / Output");
    assert_eq!(
        graph::get(&s.session.snapshot().document)
            .unwrap()
            .nodes
            .iter()
            .filter(|node| node.kind == "output")
            .count(),
        1
    );
    let after_output = s.session.snapshot().document;
    let output_revision = s.session.revision();
    search_composition_node(&mut s, &ctx, "output");
    click_composition_label(&mut s, &ctx, "Viewer / Output");
    assert_eq!(s.session.snapshot().document, after_output);
    assert_eq!(s.session.revision(), output_revision);
    assert_eq!(output_revision, initial_revision + 1);

    for camera in [false, true] {
        let mut s = studio();
        let ctx = egui::Context::default();
        let mut doc = s.session.snapshot().document;
        let layer_id = if camera {
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == s.selected)
                .unwrap();
            layer.kind = "camera".into();
            layer.source = None;
            layer.camera = Some(Camera {
                zoom: 1000.,
                depth_of_field:None,
                projection_offset: [0., 0.],
            });
            layer.scene_3d = true;
            layer.object_transform = Some(ObjectTransform::default());
            let id = layer.id.clone();
            aetherflow_headless::editor::feature(&mut doc, "scene-3d.v1");
            aetherflow_headless::editor::feature(&mut doc, "object-transform-3d.v1");
            aetherflow_headless::editor::feature(&mut doc, "camera-layers.v1");
            id
        } else {
            aetherflow_headless::editor::feature(&mut doc, "media-sources.v1");
            doc.assets.push(ProjectItem {
                path_geometry: None,
                primitive: None,
                shape: None,
                path: Some("audio-input.wav".into()),
                duration: Some(1.),
                id: "audio-input".into(),
                name: "Audio Input".into(),
                kind: "audio".into(),
                size: [1., 1.],
                color_linear: [1.; 4],
            });
            let (id, Command::ReplaceDocument { document }) =
                editor::instance(&doc, "audio-input").unwrap()
            else {
                unreachable!()
            };
            doc = document;
            id
        };
        let mut input_graph = graph::Graph::default();
        let mut input = graph::new_node(&input_graph, "source");
        input.layer = Some(layer_id.clone());
        input_graph.nodes.push(input);
        graph::store(&mut doc, &input_graph);
        doc.validate().unwrap();
        s.replace_project(doc);
        s.selected = layer_id;
        s.sync_fields();
        let before = s.session.snapshot().document;
        let revision = s.session.revision();
        let history = s.session.history().current;
        composition_text_positions(&mut s, &ctx, vec![]);
        search_composition_node(&mut s, &ctx, "object input");
        click_composition_label(&mut s, &ctx, "Object Input");
        assert_eq!(s.session.snapshot().document, before);
        assert_eq!(s.session.revision(), revision);
        assert_eq!(s.session.history().current, history);
    }
}

#[test]
fn timeline_stack_menu_adds_canonical_source_and_reuses_layer_selection() {
    use aetherflow_headless::node_graph as graph;
    let mut s = studio();
    let ctx = egui::Context::default();
    let selected_layer = s.selected.clone();
    let mut before = s.session.snapshot().document;
    let mut other_layer = before.composition().layers[0].clone();
    other_layer.id = "timeline-stack-other-layer".into();
    other_layer.name = "Other timeline layer".into();
    let composition = before.composition_mut();
    composition.layers.push(other_layer.clone());
    composition.layer_order.push(other_layer.id.clone());
    let mut existing_graph = graph::Graph::default();
    let mut input = graph::new_node(&existing_graph, "source");
    input.layer = Some(selected_layer.clone());
    let input_id = input.id.clone();
    existing_graph.nodes.push(input);
    let mut output = graph::new_node(&existing_graph, "output");
    output.source = Some(input_id);
    existing_graph.nodes.push(output);
    existing_graph.enabled = true;
    graph::store(&mut before, &existing_graph);
    s.replace_project(before.clone());
    let before = s.session.snapshot().document;
    let original_order = before.composition().layer_order.clone();
    composition_text_positions(&mut s, &ctx, vec![]);
    let revision = s.session.revision();
    let history = s.session.history().current;
    search_composition_node(&mut s, &ctx, "timeline stack");
    assert!(composition_menu_frame(&mut s, &ctx, vec![]).contains_key("Timeline Stack"));
    click_composition_label(&mut s, &ctx, "Timeline Stack");

    let after = s.session.snapshot().document;
    let timeline_graph = graph::get(&after).unwrap();
    assert!(timeline_graph
        .nodes
        .iter()
        .any(|node| node.kind == "composition_stack" && node.name == "Timeline Stack"));
    for original_node in &existing_graph.nodes {
        assert!(timeline_graph.nodes.contains(original_node));
    }
    let old_output = existing_graph
        .nodes
        .iter()
        .find(|node| node.kind == "output")
        .unwrap();
    assert_eq!(
        timeline_graph
            .nodes
            .iter()
            .find(|node| node.id == old_output.id)
            .unwrap()
            .source,
        old_output.source
    );
    assert!(after
        .required_features
        .contains(&"composition-stack.v1".to_owned()));
    assert_eq!(after.composition().layer_order, original_order);
    assert_eq!(s.selected, selected_layer);
    assert_eq!(s.session.revision(), revision + 1);
    assert_eq!(s.session.history().current, history + 1);

    let stack = timeline_graph
        .nodes
        .iter()
        .find(|node| node.kind == "composition_stack")
        .unwrap();
    s.authoring.nodes.graph_selected = Some(stack.id.clone());
    let labels = composition_text_positions(&mut s, &ctx, vec![]);
    assert!(labels
        .keys()
        .any(|label| label.contains("canonical composition layer list above")));
    assert!(labels.contains_key(
        &after
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == selected_layer)
            .unwrap()
            .name
    ));
    let revision_before_layer_selection = s.session.revision();
    let history_before_layer_selection = s.session.history().current;
    // Selecting the Stack changes the inspector/canvas layout. Let egui settle
    // that layout, then use the top-most visible occurrence (the canonical list
    // row); the same name is also painted beside the graph's input socket.
    composition_text_positions(&mut s, &ctx, vec![]);
    let visible_matches: Vec<_> = visible_composition_text_occurrences(&mut s, &ctx)
        .into_iter()
        .filter(|(label, _, _)| label == "Other timeline layer")
        .collect();
    let (_, layer_row, layer_clip) = visible_matches
        .iter()
        .min_by(|left, right| left.1.y.total_cmp(&right.1.y))
        .expect("visible canonical timeline row");
    assert!(layer_clip.contains(*layer_row));
    click_composition_position(&mut s, &ctx, *layer_row);
    assert_eq!(s.selected, "timeline-stack-other-layer");
    assert_eq!(
        s.authoring.nodes.graph_selected.as_deref(),
        Some(stack.id.as_str())
    );
    assert_eq!(s.session.revision(), revision_before_layer_selection);
    assert_eq!(s.session.history().current, history_before_layer_selection);
    s.history(false);
    assert_eq!(s.session.snapshot().document, before);
}

#[test]
fn analysis_panels_own_delete_and_space_without_changing_background_layers() {
    for panel in ["Tracking", "Chroma Key"] {
        let mut s = studio();
        let ctx = egui::Context::default();
        let before = s.session.snapshot().document;
        for key in [None, Some(egui::Key::Delete), Some(egui::Key::Space)] {
            let mut events = vec![egui::Event::PointerMoved(egui::pos2(100., 100.))];
            if let Some(key) = key {
                events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 500.),
                    )),
                    events,
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        s.ux.panel_regions
                            .insert(panel.into(), (ui.max_rect(), ui.layer_id()));
                    });
                    s.app_shortcuts(&ctx);
                },
            );
            output.textures_delta.clear();
        }
        assert_eq!(s.session.snapshot().document, before);
        assert!(!s.playing);
    }
}

fn navigation_graph_studio() -> (Studio, String, String, String) {
    use aetherflow_headless::node_graph as graph;
    let mut s = studio();
    let mut doc = s.session.snapshot().document;
    let input_layer = s.selected.clone();
    let alternate_layer = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id != input_layer && graph::source_output(&doc, &layer.id).is_some())
        .map(|layer| layer.id.clone())
        .expect("second image source for selection sync");
    let composition = doc.composition().id.clone();
    let mut graph_doc = graph::Graph {
        enabled: true,
        ..Default::default()
    };
    let mut input = graph::new_node(&graph_doc, "source");
    input.name = "Bound image".into();
    input.layer = Some(input_layer.clone());
    input.position = [80., 70.];
    let input_id = input.id.clone();
    graph_doc.nodes.push(input);
    let mut output = graph::new_node(&graph_doc, "output");
    output.name = "Final image".into();
    output.position = [900., 640.];
    output.source = Some(input_id.clone());
    let output_id = output.id.clone();
    graph_doc.nodes.push(output);
    graph::store_for_composition(&mut doc, &composition, &graph_doc);
    doc.validate().unwrap();
    s.replace_project(doc);
    s.select_layer(&alternate_layer);
    (s, composition, input_id, output_id)
}

fn graph_scene_view(
    s: &Studio,
    ctx: &egui::Context,
    composition: &str,
) -> super::composition_nodes::GraphSceneView {
    let snapshot = s.session.snapshot();
    let id = egui::Id::new(("composition-graph-scene", snapshot.session_id, &composition));
    ctx.data(|data| data.get_temp::<super::composition_nodes::GraphSceneView>(id))
        .expect("graph scene state")
}

fn graph_wire_segments(s: &mut Studio, ctx: &egui::Context) -> Vec<[egui::Pos2; 2]> {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            ..Default::default()
        },
        |root| {
            s.app_shortcuts(ctx);
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
            s.timeline_playback_shortcut(ctx);
        },
    );
    let segments = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::LineSegment { points, stroke }
                if stroke.color == Color32::from_rgb(135, 115, 190) =>
            {
                Some(*points)
            }
            _ => None,
        })
        .collect();
    output.textures_delta.clear();
    segments
}

fn graph_position(s: &Studio, composition: &str, node: &str) -> [f32; 2] {
    let key = format!("graph:{composition}:{node}");
    if let Some(position) = s.ux.prefs.node_positions.get(&key) {
        return *position;
    }
    let document = s.session.snapshot().document;
    aetherflow_headless::node_graph::get_for_composition(&document, composition)
        .unwrap()
        .nodes
        .iter()
        .find(|candidate| candidate.id == node)
        .unwrap()
        .position
}

fn drag_graph_node(s: &mut Studio, ctx: &egui::Context, name: &str, delta: egui::Vec2) {
    let position = *composition_menu_frame(s, ctx, vec![])
        .get(name)
        .unwrap_or_else(|| panic!("missing graph node label: {name}"));
    composition_menu_frame(
        s,
        ctx,
        vec![
            egui::Event::PointerMoved(position),
            button(position, true, false),
        ],
    );
    composition_menu_frame(s, ctx, vec![egui::Event::PointerMoved(position + delta)]);
    composition_menu_frame(s, ctx, vec![button(position + delta, false, false)]);
}

fn graph_connection_preview_endpoint(
    s: &mut Studio,
    ctx: &egui::Context,
    pointer: egui::Pos2,
) -> Option<egui::Pos2> {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 600.),
            )),
            events: vec![egui::Event::PointerMoved(pointer)],
            ..Default::default()
        },
        |root| {
            s.app_shortcuts(ctx);
            egui::CentralPanel::default().show(root, |ui| s.composition_nodes(ui));
            s.timeline_playback_shortcut(ctx);
        },
    );
    let endpoint = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::LineSegment { points, stroke } if stroke.color == Color32::WHITE => {
                Some(points[1])
            }
            _ => None,
        })
        .next_back();
    output.textures_delta.clear();
    endpoint
}

#[test]
fn composition_graph_find_and_frame_are_view_only_and_sync_layer_selection() {
    use aetherflow_headless::node_graph as graph;
    let (mut s, composition, input_id, output_id) = navigation_graph_studio();
    let ctx = egui::Context::default();
    let document = s.session.snapshot().document;
    let revision = s.session.revision();
    let history = s.session.history().current;
    let edges = graph::get_for_composition(&document, &composition).unwrap();

    composition_menu_frame(&mut s, &ctx, vec![]);
    click_composition_label(&mut s, &ctx, "Fit graph");
    let fit = graph_scene_view(&s, &ctx, &composition);
    assert!(fit.rect.width() > 900.);
    assert!(fit.rect.height() > 600.);
    assert!(fit.rect.contains(egui::pos2(80., 70.)));
    assert!(fit.rect.contains(egui::pos2(1065., 728.)));

    s.authoring.nodes.graph_selected = Some(output_id.clone());
    click_composition_label(&mut s, &ctx, "Frame selected");
    let selected_frame = graph_scene_view(&s, &ctx, &composition);
    assert!(selected_frame.rect.width() < fit.rect.width());
    assert!(selected_frame.rect.contains(egui::pos2(982., 684.)));
    for _ in 0..3 {
        composition_menu_frame(&mut s, &ctx, vec![]);
    }
    let persistent_fit = graph_scene_view(&s, &ctx, &composition);
    assert_eq!(persistent_fit.min_zoom, fit.min_zoom);
    click_composition_label(&mut s, &ctx, "Fit graph");
    let refit = graph_scene_view(&s, &ctx, &composition);
    for _ in 0..3 {
        composition_menu_frame(&mut s, &ctx, vec![]);
    }
    let refit_after_frames = graph_scene_view(&s, &ctx, &composition);
    assert_eq!(refit.rect, refit_after_frames.rect);

    click_composition_label(&mut s, &ctx, "Find node");
    let find = composition_menu_frame(&mut s, &ctx, vec![])
        .get("Search graph nodes")
        .copied()
        .expect("find graph node field");
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(find), button(find, true, false)],
    );
    composition_menu_frame(&mut s, &ctx, vec![button(find, false, false)]);
    composition_menu_frame(&mut s, &ctx, vec![egui::Event::Text("Object Input".into())]);
    let results = composition_menu_frame(&mut s, &ctx, vec![]);
    assert!(results.contains_key("Bound image · Object Input"));
    click_composition_label(&mut s, &ctx, "Bound image · Object Input");
    assert_eq!(
        s.authoring.nodes.graph_selected.as_deref(),
        Some(input_id.as_str())
    );
    let bound_layer = graph::get_for_composition(&document, &composition)
        .unwrap()
        .nodes
        .iter()
        .find(|node| node.id == input_id)
        .unwrap()
        .layer
        .clone()
        .unwrap();
    assert_eq!(s.selected, bound_layer);
    assert_eq!(s.session.snapshot().document, document);
    assert_eq!(s.session.revision(), revision);
    assert_eq!(s.session.history().current, history);
    assert_eq!(
        graph::get_for_composition(&s.session.snapshot().document, &composition).unwrap(),
        edges
    );
}

#[test]
fn composition_graph_scene_zoom_drag_and_pan_use_view_transform_only() {
    use aetherflow_headless::node_graph as graph;
    let (mut s, composition, input_id, output_id) = navigation_graph_studio();
    let ctx = egui::Context::default();
    // A wide graph needs a fit zoom below the normal user zoom floor.
    s.ux.prefs.node_positions.insert(
        format!("graph:{composition}:{output_id}"),
        [15_000., 10_000.],
    );
    composition_menu_frame(&mut s, &ctx, vec![]);
    click_composition_label(&mut s, &ctx, "Fit graph");
    let fitted = graph_scene_view(&s, &ctx, &composition);
    assert!(fitted.min_zoom < 0.1);
    for _ in 0..3 {
        composition_menu_frame(&mut s, &ctx, vec![]);
    }
    assert_eq!(
        graph_scene_view(&s, &ctx, &composition).min_zoom,
        fitted.min_zoom
    );

    let initial_scale = graph_scene_view(&s, &ctx, &composition).to_global.scaling;
    let original = graph_position(&s, &composition, &input_id);
    drag_graph_node(&mut s, &ctx, "Bound image", egui::vec2(40., 20.));
    let at_first_zoom = graph_position(&s, &composition, &input_id);
    let first_delta = [
        at_first_zoom[0] - original[0],
        at_first_zoom[1] - original[1],
    ];
    assert!((first_delta[0] * initial_scale - 40.).abs() < 2.);
    assert!((first_delta[1] * initial_scale - 20.).abs() < 2.);

    let node_center = *composition_menu_frame(&mut s, &ctx, vec![])
        .get("Bound image")
        .unwrap();
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(node_center),
            egui::Event::Zoom(1.5),
        ],
    );
    let zoomed_scale = graph_scene_view(&s, &ctx, &composition).to_global.scaling;
    assert!(zoomed_scale > initial_scale);
    let before_second_drag = graph_position(&s, &composition, &input_id);
    drag_graph_node(&mut s, &ctx, "Bound image", egui::vec2(30., 15.));
    let after_second_drag = graph_position(&s, &composition, &input_id);
    assert!(((after_second_drag[0] - before_second_drag[0]) * zoomed_scale - 30.).abs() < 2.);
    assert!(((after_second_drag[1] - before_second_drag[1]) * zoomed_scale - 15.).abs() < 2.);
    let after_drag_document = s.session.snapshot().document;
    let history_after_drags = s.session.history().current;
    let revision_after_drags = s.session.revision();

    s.authoring.nodes.graph_connection = Some(input_id.clone());
    let target = *composition_menu_frame(&mut s, &ctx, vec![])
        .get("Final image")
        .unwrap();
    let preview_endpoint = graph_connection_preview_endpoint(&mut s, &ctx, target).unwrap();
    assert!((preview_endpoint.x - target.x).abs() < 1.);
    assert!((preview_endpoint.y - target.y).abs() < 1.);
    s.authoring.nodes.graph_connection = None;

    let before_pan = graph_scene_view(&s, &ctx, &composition);
    let node_center = *composition_menu_frame(&mut s, &ctx, vec![])
        .get("Bound image")
        .unwrap();
    // Middle drag should pan even when started over a node header; primary
    // drag remains reserved for moving that node.
    let pan_start = node_center;
    let pan_end = pan_start + egui::vec2(55., 25.);
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(pan_start),
            egui::Event::PointerButton {
                pos: pan_start,
                button: egui::PointerButton::Middle,
                pressed: true,
                modifiers: Default::default(),
            },
        ],
    );
    composition_menu_frame(&mut s, &ctx, vec![egui::Event::PointerMoved(pan_end)]);
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![egui::Event::PointerButton {
            pos: pan_end,
            button: egui::PointerButton::Middle,
            pressed: false,
            modifiers: Default::default(),
        }],
    );
    let after_pan = graph_scene_view(&s, &ctx, &composition);
    assert_ne!(after_pan.rect, before_pan.rect);
    assert_eq!(
        graph_position(&s, &composition, &input_id),
        after_second_drag
    );
    assert_eq!(s.session.snapshot().document, after_drag_document);
    assert_eq!(s.session.revision(), revision_after_drags);
    assert_eq!(s.session.history().current, history_after_drags);
    assert_eq!(
        graph::get_for_composition(&s.session.snapshot().document, &composition).unwrap(),
        graph::get_for_composition(&after_drag_document, &composition).unwrap()
    );

    click_composition_label(&mut s, &ctx, "Find node");
    let field = *composition_menu_frame(&mut s, &ctx, vec![])
        .get("Search graph nodes")
        .unwrap();
    let before_field_scroll = graph_scene_view(&s, &ctx, &composition);
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(field),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., 40.),
                phase: egui::TouchPhase::Move,
                modifiers: Default::default(),
            },
        ],
    );
    let after_field_scroll = graph_scene_view(&s, &ctx, &composition);
    assert_eq!(after_field_scroll.rect, before_field_scroll.rect);
    assert_eq!(after_field_scroll.to_global, before_field_scroll.to_global);
}

#[test]
fn graph_multi_selection_sync_and_group_drag_are_transient_and_undoable() {
    use aetherflow_headless::node_graph as graph;
    let (mut s, composition, first_input, output_id) = navigation_graph_studio();
    let mut document = s.session.snapshot().document;
    let second_layer = document
        .composition()
        .layers
        .iter()
        .find(|layer| {
            layer.id != s.selected && graph::source_output(&document, &layer.id).is_some()
        })
        .map(|layer| layer.id.clone())
        .expect("second image layer");
    let mut graph_doc = graph::get_for_composition(&document, &composition).unwrap();
    let first_layer = graph_doc
        .nodes
        .iter()
        .find(|node| node.id == first_input)
        .unwrap()
        .layer
        .clone()
        .unwrap();
    let mut second = graph::new_node(&graph_doc, "source");
    second.name = "Second input".into();
    second.layer = Some(second_layer.clone());
    second.position = [440., 300.];
    let second_input = second.id.clone();
    graph_doc.nodes.push(second);
    graph::store_for_composition(&mut document, &composition, &graph_doc);
    s.replace_project(document);
    let selection_document = s.session.snapshot().document;
    let selection_revision = s.session.revision();
    let selection_history = s.session.history().current;

    let ctx = egui::Context::default();
    composition_menu_frame(&mut s, &ctx, vec![]);
    click_graph_node_with_modifiers(&mut s, &ctx, "Bound image", egui::Modifiers::default());
    assert_eq!(
        s.authoring.nodes.graph_selection,
        [first_input.clone()].into_iter().collect()
    );
    assert_eq!(
        s.selected,
        graph::get_for_composition(&s.session.snapshot().document, &composition)
            .unwrap()
            .nodes
            .iter()
            .find(|node| node.id == first_input)
            .unwrap()
            .layer
            .clone()
            .unwrap()
    );

    let command = egui::Modifiers {
        command: true,
        ..Default::default()
    };
    click_graph_node_with_modifiers(&mut s, &ctx, "Second input", command);
    assert_eq!(
        s.authoring.nodes.graph_selection,
        [first_input.clone(), second_input.clone()]
            .into_iter()
            .collect()
    );
    assert_eq!(
        s.selected_ids(),
        [first_layer.clone(), second_layer.clone()]
            .into_iter()
            .collect()
    );
    click_graph_node_with_modifiers(&mut s, &ctx, "Second input", command);
    assert_eq!(
        s.authoring.nodes.graph_selection,
        [first_input.clone()].into_iter().collect()
    );

    click_graph_node_with_modifiers(
        &mut s,
        &ctx,
        "Second input",
        egui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(
        s.authoring.nodes.graph_selection,
        [first_input.clone(), second_input.clone()]
            .into_iter()
            .collect()
    );
    let selected_layers = s.selected_ids();
    click_graph_node_with_modifiers(&mut s, &ctx, "Final image", egui::Modifiers::default());
    assert_eq!(
        s.selected_ids(),
        selected_layers,
        "processing-only selection must not invent layer ownership"
    );

    // Restore the two Object Input selection for group movement.
    click_graph_node_with_modifiers(&mut s, &ctx, "Bound image", egui::Modifiers::default());
    click_graph_node_with_modifiers(
        &mut s,
        &ctx,
        "Second input",
        egui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(s.session.snapshot().document, selection_document);
    assert_eq!(s.session.revision(), selection_revision);
    assert_eq!(s.session.history().current, selection_history);
    click_composition_label(&mut s, &ctx, "Fit graph");
    let before_doc = s.session.snapshot().document;
    let before_graph = graph::get_for_composition(&before_doc, &composition).unwrap();
    let first_before = before_graph
        .nodes
        .iter()
        .find(|node| node.id == first_input)
        .unwrap()
        .position;
    let second_before = before_graph
        .nodes
        .iter()
        .find(|node| node.id == second_input)
        .unwrap()
        .position;
    let output_before = before_graph
        .nodes
        .iter()
        .find(|node| node.id == output_id)
        .unwrap()
        .position;
    let order_before = before_doc.composition().layer_order.clone();
    let history_before = s.session.history().current;
    let wire_before = graph_wire_segments(&mut s, &ctx);
    assert_eq!(wire_before.len(), 1, "fixture has one visible graph edge");
    drag_graph_node(&mut s, &ctx, "Bound image", egui::vec2(36., 24.));
    let after = s.session.snapshot();
    let after_graph = graph::get_for_composition(&after.document, &composition).unwrap();
    let first_after = after_graph
        .nodes
        .iter()
        .find(|node| node.id == first_input)
        .unwrap()
        .position;
    let second_after = after_graph
        .nodes
        .iter()
        .find(|node| node.id == second_input)
        .unwrap()
        .position;
    assert_ne!(first_after, first_before);
    assert_ne!(second_after, second_before);
    assert_eq!(
        [
            first_after[0] - first_before[0],
            first_after[1] - first_before[1]
        ],
        [
            second_after[0] - second_before[0],
            second_after[1] - second_before[1]
        ],
        "selected graph nodes move as a group"
    );
    assert_eq!(
        s.authoring.nodes.graph_selection,
        [first_input.clone(), second_input.clone()]
            .into_iter()
            .collect()
    );
    assert_eq!(
        after_graph
            .nodes
            .iter()
            .find(|node| node.id == output_id)
            .unwrap()
            .position,
        output_before
    );
    assert_eq!(
        after.document.composition().layer_order,
        order_before,
        "graph layout must not edit timeline order"
    );
    assert_eq!(
        after_graph
            .nodes
            .iter()
            .find(|node| node.id == output_id)
            .unwrap()
            .source,
        before_graph
            .nodes
            .iter()
            .find(|node| node.id == output_id)
            .unwrap()
            .source
    );
    assert_eq!(
        s.session.history().current,
        history_before + 1,
        "group drag is one undoable document edit"
    );
    let wire_after = graph_wire_segments(&mut s, &ctx);
    assert_eq!(wire_after.len(), 1);
    assert!((wire_after[0][0].x - wire_before[0][0].x - 36.).abs() < 2.);
    assert!((wire_after[0][0].y - wire_before[0][0].y - 24.).abs() < 2.);
    assert!((wire_after[0][1].x - wire_before[0][1].x).abs() < 2.);
    assert!((wire_after[0][1].y - wire_before[0][1].y).abs() < 2.);
    let reopened: aetherflow_headless::document::Document =
        serde_json::from_str(&serde_json::to_string(&after.document).unwrap()).unwrap();
    assert_eq!(
        graph::get_for_composition(&reopened, &composition).unwrap(),
        after_graph
    );

    s.history(false);
    composition_menu_frame(&mut s, &ctx, vec![]);
    let undone = graph::get_for_composition(&s.session.snapshot().document, &composition).unwrap();
    assert_eq!(
        undone
            .nodes
            .iter()
            .find(|node| node.id == first_input)
            .unwrap()
            .position,
        first_before
    );
    assert_eq!(
        undone
            .nodes
            .iter()
            .find(|node| node.id == second_input)
            .unwrap()
            .position,
        second_before
    );
    s.history(true);
    composition_menu_frame(&mut s, &ctx, vec![]);
    let redone = graph::get_for_composition(&s.session.snapshot().document, &composition).unwrap();
    assert_eq!(
        redone
            .nodes
            .iter()
            .find(|node| node.id == first_input)
            .unwrap()
            .position,
        first_after
    );
    assert_eq!(
        redone
            .nodes
            .iter()
            .find(|node| node.id == second_input)
            .unwrap()
            .position,
        second_after
    );

    let history_before_cancel = s.session.history().current;
    let revision_before_cancel = s.session.revision();
    let cancel_start = *composition_menu_frame(&mut s, &ctx, vec![])
        .get("Bound image")
        .unwrap();
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(cancel_start),
            button(cancel_start, true, false),
        ],
    );
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(
            cancel_start + egui::vec2(25., 16.),
        )],
    );
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    composition_menu_frame(&mut s, &ctx, vec![]);
    assert_eq!(s.session.history().current, history_before_cancel);
    assert_eq!(s.session.revision(), revision_before_cancel);
    let after_cancel =
        graph::get_for_composition(&s.session.snapshot().document, &composition).unwrap();
    assert_eq!(
        after_cancel
            .nodes
            .iter()
            .find(|node| node.id == first_input)
            .unwrap()
            .position,
        first_after
    );

    let history_before_outside = s.session.history().current;
    let revision_before_outside = s.session.revision();
    let outside_start = *composition_menu_frame(&mut s, &ctx, vec![])
        .get("Bound image")
        .unwrap();
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(outside_start),
            button(outside_start, true, false),
        ],
    );
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(
            outside_start + egui::vec2(20., 15.),
        )],
    );
    composition_menu_frame(
        &mut s,
        &ctx,
        vec![button(egui::pos2(950., 700.), false, false)],
    );
    composition_menu_frame(&mut s, &ctx, vec![]);
    assert_eq!(s.session.history().current, history_before_outside);
    assert_eq!(s.session.revision(), revision_before_outside);
    assert!(s.authoring.nodes.graph_drag.is_none());

    // A layer binding that becomes unresolved is retained visibly in the graph,
    // but mapping that node back to the timeline must leave timeline selection alone.
    let timeline_before_missing = s.selected_ids();
    let mut missing_doc = s.session.snapshot().document;
    let mut missing_graph = graph::get_for_composition(&missing_doc, &composition).unwrap();
    missing_graph
        .nodes
        .iter_mut()
        .find(|node| node.id == first_input)
        .unwrap()
        .layer = Some("deleted-layer".into());
    graph::store_for_composition(&mut missing_doc, &composition, &missing_graph);
    s.replace_project(missing_doc);
    s.authoring
        .nodes
        .select_graph_node(&first_input, egui::Modifiers::default());
    s.authoring.nodes.select_graph_node(
        &second_input,
        egui::Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    composition_menu_frame(&mut s, &ctx, vec![]);
    assert_eq!(s.selected_ids(), timeline_before_missing);

    // Removing a selected graph node prunes its stale node ID on the next frame.
    let mut pruned_doc = s.session.snapshot().document;
    let mut pruned_graph = graph::get_for_composition(&pruned_doc, &composition).unwrap();
    pruned_graph.nodes.retain(|node| node.id != second_input);
    graph::store_for_composition(&mut pruned_doc, &composition, &pruned_graph);
    s.replace_project(pruned_doc);
    composition_menu_frame(&mut s, &ctx, vec![]);
    assert!(!s.authoring.nodes.graph_selection.contains(&second_input));
}

#[test]
fn composition_graph_scene_handles_empty_graph_without_mutation() {
    use aetherflow_headless::node_graph as graph;
    let mut s = studio();
    let mut document = s.session.snapshot().document;
    let composition = document.composition().id.clone();
    graph::store_for_composition(&mut document, &composition, &graph::Graph::default());
    document.validate().unwrap();
    s.replace_project(document.clone());
    let revision = s.session.revision();
    let history = s.session.history().current;
    let ctx = egui::Context::default();
    composition_menu_frame(&mut s, &ctx, vec![]);
    let view = graph_scene_view(&s, &ctx, &composition);
    assert!(view.rect.is_finite());
    assert!(view.rect.width() > 0. && view.rect.height() > 0.);
    assert!(view.to_global.scaling.is_finite());
    click_composition_label(&mut s, &ctx, "Fit graph");
    click_composition_label(&mut s, &ctx, "Find node");
    assert_eq!(s.session.snapshot().document, document);
    assert_eq!(s.session.revision(), revision);
    assert_eq!(s.session.history().current, history);
}

#[test]
fn adaptive_object_input_binds_canonical_stack_rows_undoably() {
    use aetherflow_headless::node_graph as graph;
    let mut s = studio();
    let ctx = egui::Context::default();
    let mut doc = s.session.snapshot().document;
    let composition_id = doc.composition().id.clone();
    let target_layer = s.selected.clone();
    let mut graph_doc = graph::Graph {
        enabled: true,
        ..Default::default()
    };
    let mut input = graph::new_node(&graph_doc, "source");
    input.name = "Bound object".into();
    input.layer = Some(target_layer.clone());
    let input_id = input.id.clone();
    graph_doc.nodes.push(input);
    let mut effect = graph::new_node(&graph_doc, "effect");
    effect.name = "Processed object".into();
    effect.source = Some(input_id.clone());
    effect.effect = Some(aetherflow_headless::effects::default_effect("invert"));
    let effect_id = effect.id.clone();
    graph_doc.nodes.push(effect);
    let stack = graph::new_node(&graph_doc, "composition_stack");
    let stack_id = stack.id.clone();
    graph_doc.nodes.push(stack);
    let mut output = graph::new_node(&graph_doc, "output");
    output.source = Some(stack_id.clone());
    graph_doc.nodes.push(output);
    graph::store_for_composition(&mut doc, &composition_id, &graph_doc);
    doc.validate().unwrap();
    s.replace_project(doc.clone());
    s.authoring.nodes.graph_selected = Some(input_id.clone());
    let initial_revision = s.session.revision();
    let initial_history = s.session.history().current;

    assert!(composition_text_positions(&mut s, &ctx, vec![])
        .contains_key("Process this layer in graph"));
    click_composition_label(&mut s, &ctx, "Process this layer in graph");
    let processed = s.session.snapshot().document;
    let processed_graph = graph::get_for_composition(&processed, &composition_id).unwrap();
    assert_eq!(
        processed_graph
            .nodes
            .iter()
            .find(|node| node.id == input_id)
            .unwrap()
            .kind,
        "layer_input"
    );
    assert!(processed
        .required_features
        .iter()
        .any(|feature| feature == "composition-stack-inputs.v1"));
    assert_eq!(s.session.revision(), initial_revision + 1);
    assert_eq!(s.session.history().current, initial_history + 1);

    // Exercise the canvas wire target: a contribution for one stable timeline
    // layer cannot be dropped onto another row's typed input socket.
    let wrong_layer = processed
        .composition()
        .layer_order
        .iter()
        .find(|layer| *layer != &target_layer)
        .unwrap()
        .clone();
    let geometries = composition_text_geometries(&mut s, &ctx);
    let effect_title = geometries
        .iter()
        .find(|(text, _, _)| text == "Processed object")
        .expect("processed node title");
    let output_label = geometries
        .iter()
        .filter(|(text, pos, _)| {
            text == "Layer" && pos.x > effect_title.1.x && pos.y > effect_title.1.y
        })
        .min_by(|(_, a, _), (_, b, _)| a.y.total_cmp(&b.y))
        .expect("typed Layer output label");
    let port_circles = composition_port_circles(&mut s, &ctx);
    let expected_output = egui::pos2(
        output_label.1.x + output_label.2.x + 9.,
        output_label.1.y + 5.,
    );
    let output_port = port_circles
        .iter()
        .filter(|(_, color)| *color == Color32::LIGHT_BLUE)
        .map(|(position, _)| *position)
        .min_by(|a, b| {
            a.distance(expected_output)
                .total_cmp(&b.distance(expected_output))
        })
        .expect("processed branch output socket");
    click_composition_position(&mut s, &ctx, output_port);
    assert_eq!(
        s.authoring.nodes.graph_connection.as_deref(),
        Some(effect_id.as_str()),
        "output={output_label:?}, point={output_port:?}, candidates={:?}, circles={:?}",
        geometries
            .iter()
            .filter(|(text, _, _)| text == "Layer")
            .collect::<Vec<_>>(),
        port_circles
    );
    let wrong_row_index = processed
        .composition()
        .layer_order
        .iter()
        .position(|layer| layer == &wrong_layer)
        .unwrap();
    let mut row_ports: Vec<_> = port_circles
        .iter()
        .filter(|(_, color)| *color == Color32::GRAY)
        .map(|(position, _)| *position)
        .collect();
    row_ports.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(row_ports.len(), processed.composition().layer_order.len());
    let wrong_input_port = row_ports[wrong_row_index];
    click_composition_position(&mut s, &ctx, wrong_input_port);
    assert!(s.status.contains("same timeline layer"));
    assert_eq!(s.session.revision(), initial_revision + 1);
    assert!(
        graph::get_for_composition(&s.session.snapshot().document, &composition_id)
            .unwrap()
            .nodes
            .iter()
            .find(|node| node.id == stack_id)
            .unwrap()
            .layer_inputs
            .is_empty()
    );

    s.authoring.nodes.graph_selected = Some(stack_id.clone());
    // Selecting the stack changes the inspector height above the canvas, so
    // use fresh screen coordinates for the positive wire gesture.
    let stack_geometries = composition_text_geometries(&mut s, &ctx);
    let stack_effect_title = stack_geometries
        .iter()
        .find(|(text, _, _)| text == "Processed object")
        .unwrap();
    let stack_output_label = stack_geometries
        .iter()
        .filter(|(text, pos, _)| {
            text == "Layer" && pos.x > stack_effect_title.1.x && pos.y > stack_effect_title.1.y
        })
        .min_by(|(_, a, _), (_, b, _)| a.y.total_cmp(&b.y))
        .unwrap();
    let stack_circles = composition_port_circles(&mut s, &ctx);
    let stack_output_port = egui::pos2(
        stack_output_label.1.x + stack_output_label.2.x + 9.,
        stack_output_label.1.y + 5.,
    );
    let output_port = stack_circles
        .iter()
        .filter(|(_, color)| *color == Color32::LIGHT_BLUE)
        .map(|(position, _)| *position)
        .min_by(|a, b| {
            a.distance(stack_output_port)
                .total_cmp(&b.distance(stack_output_port))
        })
        .unwrap();
    let mut matching_rows: Vec<_> = stack_circles
        .iter()
        .filter(|(_, color)| *color == Color32::GRAY)
        .map(|(position, _)| *position)
        .collect();
    matching_rows.sort_by(|a, b| a.y.total_cmp(&b.y));
    let matching_row_index = processed
        .composition()
        .layer_order
        .iter()
        .position(|layer| layer == &target_layer)
        .unwrap();
    let matching_port = matching_rows[matching_row_index];
    click_composition_position(&mut s, &ctx, output_port);
    assert_eq!(
        s.authoring.nodes.graph_connection.as_deref(),
        Some(effect_id.as_str()),
        "canvas output socket starts a typed contribution wire"
    );
    click_composition_position(&mut s, &ctx, matching_port);

    let connected = s.session.snapshot().document;
    let connected_graph = graph::get_for_composition(&connected, &composition_id).unwrap();
    assert_eq!(
        connected_graph
            .nodes
            .iter()
            .find(|node| node.id == stack_id)
            .unwrap()
            .layer_inputs,
        vec![graph::LayerInputBinding {
            layer_id: target_layer.clone(),
            node_id: effect_id.clone()
        }],
        "status={:?}, target_layer={target_layer}, source={output_port:?}, target={matching_port:?}, rows={row_ports:?}, candidate={:?}",
        s.status,
        graph::contribution_layer_for_node(&connected_graph, &effect_id)
    );
    assert_eq!(
        connected_graph
            .nodes
            .iter()
            .find(|node| node.id == effect_id)
            .unwrap()
            .source
            .as_deref(),
        Some(input_id.as_str()),
        "binding a stack row must preserve the user's processing edge"
    );
    assert!(composition_wire_colors(&mut s, &ctx).contains(&Color32::from_rgb(105, 180, 210)));
    assert_eq!(s.session.revision(), initial_revision + 2);
    assert_eq!(s.session.history().current, initial_history + 2);
    let reopened = Document::parse(&connected.serialize().unwrap()).unwrap();
    assert_eq!(
        graph::get_for_composition(&reopened, &composition_id).unwrap(),
        connected_graph
    );
    assert!(composition_text_occurrences(&mut s, &ctx)
        .iter()
        .any(|(text, _)| text == "Processed object"));

    s.history(false);
    assert_eq!(
        graph::get_for_composition(&s.session.snapshot().document, &composition_id)
            .unwrap()
            .nodes
            .iter()
            .find(|node| node.id == stack_id)
            .unwrap()
            .layer_inputs
            .len(),
        0
    );
    s.history(false);
    assert_eq!(
        graph::get_for_composition(&s.session.snapshot().document, &composition_id)
            .unwrap()
            .nodes
            .iter()
            .find(|node| node.id == input_id)
            .unwrap()
            .kind,
        "source"
    );
    s.history(true);
    s.history(true);
    assert_eq!(
        graph::get_for_composition(&s.session.snapshot().document, &composition_id)
            .unwrap()
            .nodes
            .iter()
            .find(|node| node.id == stack_id)
            .unwrap()
            .layer_inputs
            .len(),
        1
    );
}

#[test]
fn missing_layer_input_binding_is_visible_and_project_remains_savable() {
    use aetherflow_headless::node_graph as graph;
    let mut s = studio();
    let ctx = egui::Context::default();
    let mut doc = s.session.snapshot().document;
    let composition_id = doc.composition().id.clone();
    let missing_layer = "removed-layer-source".to_owned();
    let mut graph_doc = graph::Graph {
        enabled: true,
        ..Default::default()
    };
    let mut input = graph::new_node(&graph_doc, "layer_input");
    input.layer = Some(missing_layer.clone());
    input.name = "Missing object input".into();
    let input_id = input.id.clone();
    graph_doc.nodes.push(input);
    let mut stack = graph::new_node(&graph_doc, "composition_stack");
    stack.layer_inputs.push(graph::LayerInputBinding {
        layer_id: missing_layer.clone(),
        node_id: input_id.clone(),
    });
    let stack_id = stack.id.clone();
    graph_doc.nodes.push(stack);
    let mut output = graph::new_node(&graph_doc, "output");
    output.source = Some(stack_id.clone());
    graph_doc.nodes.push(output);
    graph::store_for_composition(&mut doc, &composition_id, &graph_doc);
    doc.validate()
        .expect("unresolved source binding stays saveable");
    let reopened = Document::parse(&doc.serialize().unwrap()).unwrap();
    assert_eq!(
        graph::get_for_composition(&reopened, &composition_id).unwrap(),
        graph_doc
    );
    s.replace_project(reopened.clone());
    // Establish the editor's session/composition selection context before
    // assigning a graph selection; the first frame intentionally clears stale
    // selection from the previously open composition.
    composition_text_positions(&mut s, &ctx, vec![]);
    let revision = s.session.revision();
    let history = s.session.history().current;

    s.authoring.nodes.graph_selected = Some(input_id);
    let input_labels = composition_text_positions(&mut s, &ctx, vec![]);
    assert!(
        input_labels
            .keys()
            .any(|text| text.contains("removed timeline layer; rebind it to continue")),
        "labels: {input_labels:?}"
    );
    s.authoring.nodes.graph_selected = Some(stack_id.clone());
    let stack_labels = composition_text_positions(&mut s, &ctx, vec![]);
    assert!(
        stack_labels
            .keys()
            .any(|text| text.contains("Missing timeline layer · removed-layer-source")),
        "labels: {stack_labels:?}"
    );
    let disconnect = *stack_labels
        .get("Disconnect")
        .expect("stale binding has an actionable disconnect control");
    click_composition_position(&mut s, &ctx, disconnect);
    assert_eq!(
        s.session.revision(),
        revision + 1,
        "Disconnect control should be one document edit"
    );
    let disconnected = s.session.snapshot().document;
    assert!(
        graph::get_for_composition(&disconnected, &composition_id)
            .unwrap()
            .nodes
            .iter()
            .find(|node| node.id == stack_id)
            .unwrap()
            .layer_inputs
            .is_empty(),
        "labels={stack_labels:?}, status={:?}, current={:?}",
        s.status,
        graph::get_for_composition(&disconnected, &composition_id)
            .unwrap()
            .nodes
            .iter()
            .find(|node| node.id == stack_id)
            .unwrap()
            .layer_inputs
    );
    assert_eq!(s.session.revision(), revision + 1);
    assert_eq!(s.session.history().current, history + 1);
    s.history(false);
    assert_eq!(s.session.snapshot().document, reopened);
    assert_eq!(s.session.revision(), revision + 2);
    assert_eq!(s.session.history().current, history);
}

#[test]
fn native_primitive_menu_commands_select_real_scene_instances() {
    let mut s = studio();
    let before = s.session.snapshot();
    let ctx = egui::Context::default();
    let (submenu,entries)=LAYER_CREATION_SUBMENUS[0];
    assert_eq!(submenu,"Primitives");
    assert_eq!(entries,&[("new_cube","New 3D Cube"),("new_sphere","New 3D Sphere"),("new_cylinder","New 3D Cylinder"),("new_plane","New 3D Plane"),("new_curve3d","New 3D Curve"),("new_curve3d_circle","New 3D Circle Curve")]);
    for &(command,_) in entries {
        s.dispatch(command, &ctx);
        let doc = s.session.snapshot().document;
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == s.selected)
            .unwrap();
        assert!(layer.scene_3d && layer.spatial_coordinates);
        let source = doc
            .assets
            .iter()
            .find(|a| Some(&a.id) == layer.source.as_ref())
            .unwrap();
        if command.starts_with("new_curve3d") {assert_eq!(source.kind,"null");assert!(source.primitive.is_none()&&source.path.is_none());let preset=if command=="new_curve3d_circle"{aetherflow_headless::curve3d::CurvePreset::Circle}else{aetherflow_headless::curve3d::CurvePreset::OpenBezier};assert_eq!(aetherflow_headless::curve3d::get(&doc,layer).unwrap(),preset.curve());}
        else{assert!(source.primitive.is_some() && source.path.is_none());if command=="new_plane"{assert!(aetherflow_headless::primitives::is_plane(source));let mesh=aetherflow_headless::primitives::source_geometry(source).unwrap();assert_eq!((mesh.0.len(),mesh.1.len()),(4,2));}}
    }
    for _ in 0..entries.len() {
        s.history(false);
    }
    assert_eq!(s.session.snapshot().document, before.document);
}

#[test]
fn native_layer_lighting_submenu_commands_create_real_lights_and_undo(){
    use aetherflow_headless::scene_lights::Kind;
    let mut s=studio();
    let before=s.session.snapshot();
    let ctx=egui::Context::default();
    let (submenu,entries)=LAYER_CREATION_SUBMENUS[1];
    assert_eq!(submenu,"Lighting");
    assert_eq!(entries,&[("new_directional_light","New Directional Light"),("new_point_light","New Point Light"),("new_spotlight","New Spotlight"),("new_area_light","New Area Light"),("new_ambient_light","New Ambient Light")]);
    assert_eq!(LAYER_CREATION_SUBMENUS.len(),2);
    for (&(command,_),kind) in entries.iter().zip([Kind::Directional,Kind::Point,Kind::Spot,Kind::Area,Kind::Ambient]){
        s.dispatch(command,&ctx);
        let layer=s.layer().unwrap();
        assert!(layer.scene_3d&&layer.camera.is_none());
        assert_eq!(layer.light.as_ref().unwrap().kind,kind);
        assert!(layer.source.is_none(),"native lights must not be replacement image/mesh assets");
    }
    assert_eq!(s.session.revision(),before.revision+entries.len() as u64);
    for _ in entries {s.history(false);}
    assert_eq!(s.session.snapshot().document,before.document);
}

fn draw_curve_controls(
    s: &mut Studio,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> (
    Vec<egui::Pos2>,
    std::collections::BTreeMap<String, egui::Pos2>,
) {
    let layer_id = s.selected.clone();
    let mut document = s.session.snapshot().document;
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .unwrap();
    let mut effect = layer.effects[0].clone();
    let mut changed = false;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500., 420.),
            )),
            events,
            ..Default::default()
        },
        |root| {
            egui::CentralPanel::default().show(root, |ui| {
                workspace::effect_parameters(ui, &mut effect, &mut changed);
            });
        },
    );
    if changed {
        document
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap()
            .effects[0] = effect;
        s.replace_project(document);
    }
    let mut points: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Circle(circle)
                if circle.fill == Color32::WHITE && (circle.radius - 3.5).abs() < 0.01 =>
            {
                Some(circle.center)
            }
            _ => None,
        })
        .collect();
    points.sort_by(|left, right| left.x.total_cmp(&right.x));
    let buttons = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if ["Add point", "Delete point", "Reset channel"].contains(&text.galley.text()) =>
            {
                Some((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.size() * 0.5,
                ))
            }
            _ => None,
        })
        .collect();
    output.textures_delta.clear();
    (points, buttons)
}

#[test]
fn curves_drag_commits_one_undo_and_escape_discards_draft() {
    let mut s = studio();
    let mut document = s.session.snapshot().document;
    let layer = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == s.selected)
        .unwrap();
    layer.effects = vec![aetherflow_headless::effects::default_effect(
        "studio.aetherflow.curves",
    )];
    aetherflow_headless::editor::feature(&mut document, "image-effects.v1");
    aetherflow_headless::editor::feature(&mut document, "color-effects.v1");
    document.validate().unwrap();
    s.replace_project(document);
    let ctx = egui::Context::default();
    let history = s.session.history().current;
    let (points, _) = draw_curve_controls(&mut s, &ctx, vec![]);
    assert_eq!(points.len(), 5);
    let selected = points[2];
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(selected),
            button(selected, true, false),
        ],
    );
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(selected + egui::vec2(0., -18.))],
    );
    assert_eq!(s.session.history().current, history);
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(selected + egui::vec2(0., -18.)),
            button(selected + egui::vec2(0., -18.), false, false),
        ],
    );
    assert_eq!(s.session.history().current, history + 1);
    let changed_mid = s.layer().unwrap().effects[0].params["curve_master_y1"];
    assert!(changed_mid > 0.5);

    let revision = s.session.revision();
    let history = s.session.history().current;
    let (points, _) = draw_curve_controls(&mut s, &ctx, vec![]);
    let selected = points[2];
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(selected),
            button(selected, true, false),
        ],
    );
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(selected + egui::vec2(0., -14.))],
    );
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![button(selected + egui::vec2(0., -14.), false, false)],
    );
    assert_eq!(s.session.revision(), revision);
    assert_eq!(s.session.history().current, history);
    assert_eq!(
        s.layer().unwrap().effects[0].params["curve_master_y1"],
        changed_mid
    );
}

#[test]
fn curves_add_delete_and_reset_are_single_document_edits() {
    let mut s = studio();
    let mut document = s.session.snapshot().document;
    document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == s.selected)
        .unwrap()
        .effects = vec![aetherflow_headless::effects::default_effect(
        "studio.aetherflow.curves",
    )];
    aetherflow_headless::editor::feature(&mut document, "image-effects.v1");
    aetherflow_headless::editor::feature(&mut document, "color-effects.v1");
    s.replace_project(document);
    let ctx = egui::Context::default();
    let (points, _) = draw_curve_controls(&mut s, &ctx, vec![]);
    let before = s.session.history().current;
    let add = egui::pos2(
        (points[1].x + points[2].x) * 0.5,
        (points[1].y + points[2].y) * 0.5,
    );
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(add), button(add, true, false)],
    );
    draw_curve_controls(&mut s, &ctx, vec![button(add, false, false)]);
    assert_eq!(s.session.history().current, before + 1);
    assert_eq!(
        s.layer().unwrap().effects[0].params["curve_master_count"],
        6.0
    );

    let (_, buttons) = draw_curve_controls(&mut s, &ctx, vec![]);
    let delete = buttons["Delete point"];
    let before = s.session.history().current;
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(delete),
            button(delete, true, false),
        ],
    );
    draw_curve_controls(&mut s, &ctx, vec![button(delete, false, false)]);
    assert_eq!(s.session.history().current, before + 1);
    assert_eq!(
        s.layer().unwrap().effects[0].params["curve_master_count"],
        5.0
    );

    let (_, buttons) = draw_curve_controls(&mut s, &ctx, vec![]);
    let reset = buttons["Reset channel"];
    let before = s.session.history().current;
    draw_curve_controls(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(reset), button(reset, true, false)],
    );
    draw_curve_controls(&mut s, &ctx, vec![button(reset, false, false)]);
    assert_eq!(s.session.history().current, before + 1);
    assert_eq!(
        s.layer().unwrap().effects[0].params["curve_master_count"],
        2.0
    );
    assert_eq!(
        s.layer().unwrap().effects[0].params["curve_master_start_y"],
        0.0
    );
    assert_eq!(
        s.layer().unwrap().effects[0].params["curve_master_end_y"],
        1.0
    );
}

#[test]
fn particle_appearance_properties_toggle_is_one_undoable_edit() {
    let mut s = fixture_effect_kinds(&["particles"]);
    let mut document = s.session.snapshot().document;
    let selected = s.selected.clone();
    document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == selected)
        .unwrap()
        .effects[0]
        .params
        .insert("particle_system_version".into(), 1.0);
    s.replace_project(document);

    let ctx = egui::Context::default();
    let labels = draw_particle_parameters(&mut s, &ctx, vec![]);
    let toggle = *labels
        .get("Vary size, rotation, and color")
        .expect("particle appearance toggle is visible");
    let history = s.session.history().current;
    draw_particle_parameters(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(toggle),
            button(toggle, true, false),
        ],
    );
    draw_particle_parameters(&mut s, &ctx, vec![button(toggle, false, false)]);

    let effect = &s.layer().unwrap().effects[0];
    assert!(effect.particle_appearance.is_some());
    assert!(s
        .session
        .snapshot()
        .document
        .required_features
        .iter()
        .any(|feature| feature == "particle-appearance.v1"));
    assert_eq!(s.session.history().current, history + 1);
    let labels = draw_particle_parameters(&mut s, &ctx, vec![]);
    for label in ["Size ×", "Rotation °", "Red ×", "Green ×", "Blue ×"] {
        assert!(
            labels.contains_key(label),
            "missing appearance control {label}"
        );
    }

    let revision = s.session.revision();
    s.session.undo(revision).unwrap();
    s.sync_fields();
    assert!(s.layer().unwrap().effects[0].particle_appearance.is_none());
    assert!(!s
        .session
        .snapshot()
        .document
        .required_features
        .iter()
        .any(|feature| feature == "particle-appearance.v1"));
}

#[test]
fn particle_over_life_toggle_adds_feature_in_same_undoable_edit() {
    let mut s = fixture_effect_kinds(&["particles"]);
    let mut document = s.session.snapshot().document;
    let selected = s.selected.clone();
    document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == selected)
        .unwrap()
        .effects[0]
        .params
        .insert("particle_system_version".into(), 1.0);
    s.replace_project(document);

    let ctx = egui::Context::default();
    let label = "Animate size, opacity, and color over life";
    let toggle = *draw_particle_parameters(&mut s, &ctx, vec![])
        .get(label)
        .expect("over-life toggle is visible");
    let history = s.session.history().current;
    draw_particle_parameters(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(toggle),
            button(toggle, true, false),
        ],
    );
    draw_particle_parameters(&mut s, &ctx, vec![button(toggle, false, false)]);

    let snapshot = s.session.snapshot();
    let effect = snapshot
        .document
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == selected)
        .unwrap()
        .effects
        .first()
        .unwrap();
    assert!(effect.particle_over_life.is_some());
    assert!(snapshot
        .document
        .required_features
        .iter()
        .any(|feature| feature == "particle-over-life.v1"));
    assert_eq!(s.session.history().current, history + 1);

    s.session.undo(s.session.revision()).unwrap();
    s.sync_fields();
    let snapshot = s.session.snapshot();
    let effect = snapshot
        .document
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == selected)
        .unwrap()
        .effects
        .first()
        .unwrap();
    assert!(effect.particle_over_life.is_none());
    assert!(!snapshot
        .document
        .required_features
        .iter()
        .any(|feature| feature == "particle-over-life.v1"));
}

#[test]
fn particle_over_life_reset_uses_neutral_values_for_size_and_opacity() {
    use aetherflow_headless::document::ParticleOverLifeV1;

    let mut s = fixture_effect_kinds(&["particles"]);
    let mut document = s.session.snapshot().document;
    let selected = s.selected.clone();
    let effect = document
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == selected)
        .unwrap()
        .effects
        .first_mut()
        .unwrap();
    effect.params.insert("particle_system_version".into(), 1.0);
    effect.particle_over_life = Some(ParticleOverLifeV1 {
        size: Some(vec![[0.0, 0.5], [1.0, 0.5]]),
        opacity: Some(vec![[0.0, 0.5], [1.0, 0.5]]),
        red: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
        green: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
        blue: Some(vec![[0.0, 1.0], [1.0, 1.0]]),
    });
    editor::feature(&mut document, "particle-over-life.v1");
    s.replace_project(document);

    let ctx = egui::Context::default();
    let labels = draw_particle_parameters(&mut s, &ctx, vec![]);
    let reset = *labels.get("Reset channel").unwrap();
    let history = s.session.history().current;
    draw_particle_parameters(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(reset), button(reset, true, false)],
    );
    draw_particle_parameters(&mut s, &ctx, vec![button(reset, false, false)]);
    assert_eq!(s.session.history().current, history + 1);
    let size = s.layer().unwrap().effects[0]
        .particle_over_life
        .as_ref()
        .unwrap()
        .size
        .clone()
        .unwrap();
    assert_eq!(size, vec![[0.0, 1.0], [1.0, 1.0]]);

    let labels = draw_particle_parameters(&mut s, &ctx, vec![]);
    let opacity_tab = *labels.get("Opacity").unwrap();
    draw_particle_parameters(
        &mut s,
        &ctx,
        vec![
            egui::Event::PointerMoved(opacity_tab),
            button(opacity_tab, true, false),
        ],
    );
    let labels = draw_particle_parameters(&mut s, &ctx, vec![button(opacity_tab, false, false)]);
    let reset = *labels.get("Reset channel").unwrap();
    let history = s.session.history().current;
    draw_particle_parameters(
        &mut s,
        &ctx,
        vec![egui::Event::PointerMoved(reset), button(reset, true, false)],
    );
    draw_particle_parameters(&mut s, &ctx, vec![button(reset, false, false)]);
    assert_eq!(s.session.history().current, history + 1);
    let opacity = s.layer().unwrap().effects[0]
        .particle_over_life
        .as_ref()
        .unwrap()
        .opacity
        .clone()
        .unwrap();
    assert_eq!(opacity, vec![[0.0, 1.0], [1.0, 1.0]]);
}

#[test]
fn atmosphere_controls_use_native_effect_inspector() {
    for (kind, label) in [("particles3d","Particle starting points"),("density3d","Buoyancy")] {
        let mut s = fixture_effect_kinds(&[kind]);
        let ctx = egui::Context::default();
        let labels=draw_particle_parameters(&mut s,&ctx,vec![]);
        assert!(labels.contains_key(label),"{kind} {labels:?}");
        if kind=="particles3d"{
            let click=|s:&mut Studio, pos|{
                draw_particle_parameters(s,&ctx,vec![egui::Event::PointerMoved(pos),button(pos,true,false)]);
                draw_particle_parameters(s,&ctx,vec![button(pos,false,false)]);
            };
            click(&mut s,labels[label]);
            let menu=draw_particle_parameters(&mut s,&ctx,vec![]);
            click(&mut s,menu["rain"]);
            let layer=s.session.document().composition().layers.iter().find(|l|l.id==s.selected).unwrap();
            assert_eq!(layer.effects[0].params["shutter"],19.);
        }
    }
}

#[test]
fn atmosphere_double_click_focuses_existing_effect_without_edit() {
    for (kind,label) in [("exposure","Exposure"),("particles3d","Particles 3D"),("density3d","Density 3D · Preview")] {
        let mut s=fixture_effect_kinds(&["invert",kind]);
        s.ux.effects_open=false;
        s.ux.prefs.hidden_panels.insert("Effects".into());
        s.ux.prefs.collapsed_panels.insert("Effects".into());
        let ctx=egui::Context::default();
        let before=s.session.snapshot();
        let labels=draw_effects(&mut s,&ctx,vec![]);
        let at=labels[label];
        click_effect_control(&mut s,&ctx,at,false);
        assert!(!s.ux.effects_open);
        click_effect_control(&mut s,&ctx,at,false);
        let labels=draw_effects(&mut s,&ctx,vec![]);
        assert!(s.ux.effects_open && !s.ux.prefs.hidden_panels.contains("Effects"));
        assert!(!s.ux.prefs.collapsed_panels.contains("Effects"));
        assert!(labels.contains_key(label) && !labels.contains_key("Invert"),"{labels:?}");
        assert!(s.session.current(&before));
        assert_eq!(s.layer().unwrap().effects.len(),2);
    }
}

#[test]
#[ignore="requires a disposable Shared-Mist fixture"]
fn linked_volume_opens_edits_and_navigates_to_source(){
    let mut s=studio();
    let ctx=egui::Context::default();
    let path=std::path::PathBuf::from(std::env::var_os("AF_FIELD_PROJECT").unwrap());
    s.perform(Action::Open(path),&ctx);
    assert_eq!(s.session.document().composition().id,"title","{}",s.status);
    s.select_layer("Foreground");
    let before=s.session.snapshot();
    let labels=draw_effects_with_height(&mut s,&ctx,vec![],1250.);
    let at=labels["Volume Instance"];
    click_effect_control(&mut s,&ctx,at,false);
    click_effect_control(&mut s,&ctx,at,false);
    let labels=draw_effects_with_height(&mut s,&ctx,vec![],1250.);
    assert!(s.ux.effects_open && labels.contains_key("Density multiplier"));
    let rect=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("plume-slider","density_gain")))).unwrap();
    let p=rect.left_center()+egui::vec2(rect.width()*0.65,0.);
    draw_effects_with_height(&mut s,&ctx,vec![egui::Event::PointerMoved(p),button(p,true,false)],1250.);
    draw_effects_with_height(&mut s,&ctx,vec![button(p,false,false)],1250.);
    assert_ne!(before.document.compositions[0],s.session.document().compositions[0]);
    assert_eq!(before.document.compositions[1..],s.session.document().compositions[1..]);
    s.session.undo(s.session.revision()).unwrap();
    assert_eq!(&before.document,s.session.document());
    s.activate_comp("field");
    assert_eq!(s.session.document().composition().layers[0].effects[0].kind,"density3d");
    s.activate_comp("alternate");
    assert_eq!(s.session.document().composition().id,"alternate");
}

#[test]
#[ignore="Disposable glass review still and editable title"]
fn review_glass_ui() {
 use aetherflow_headless::{storage,session::Session};
 let dir=std::path::PathBuf::from(std::env::var_os("GLASS_SCREEN_TEST").unwrap());
 for file in ["Still-Dry.afp","Title-Dry.afp"] {
 let mut s=studio();
 let d=storage::open(&dir.join(file)).unwrap();
 let id=d.composition().layers[0].id.clone();
 s.session=Session::new(d).unwrap();s.select_layer(&id);s.sync_fields();
 let before=s.session.snapshot();
 s.apply_effect_to_selection("rain_glass");
 assert_eq!(s.session.document().composition().layers[0].effects.len(),1,"{}",s.status);
 s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&before.document);
 s.session.redo(s.session.revision()).unwrap();
 let ctx=egui::Context::default();
 let draw=|s:&mut Studio,events|draw_effects_with_height(s,&ctx,events,2400.);
 let click=|s:&mut Studio,p:egui::Pos2|{
 draw(s,vec![egui::Event::PointerMoved(p),button(p,true,false)]);
 draw(s,vec![button(p,false,false)]);
 draw(s,vec![])
 };
 let mut labels=draw(&mut s,vec![]);
 for (label,option,key,id) in [("Refracted source","cyan reflection","reflection","cyan"),("cyan reflection","amber reflection","reflection","amber"),("Full bounds","Inset glass","mask","pane-mask")]{
 let at=*labels.get(label).unwrap_or_else(||panic!("Missing {label}: {:?}",labels.keys()));
 let menu=click(&mut s,at);
 let at=*menu.get(option).unwrap_or_else(||panic!("Missing {option}: {:?}",menu.keys()));
 labels=click(&mut s,at);
 assert_eq!(s.session.document().composition().layers[0].effects[0].rain_inputs[key],id);
 }
 for key in ["radius_max","density","trail","refraction","highlight","glass_blur","persistence","coalescence","shape_variation","bead_aspect","lens_power","film_width","width_variation","flow_coupling"]{
 let snap=s.session.snapshot();
 let rect=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("plume-slider",key)))).unwrap_or_else(||panic!("Missing {key}"));
 let pt=rect.left_center()+egui::vec2(rect.width()*0.63,0.);
 click(&mut s,pt);
 let v=|doc:&aetherflow_headless::document::Document|doc.composition().layers[0].effects[0].params[key];
 assert_ne!(v(s.session.document()),v(&snap.document),"{key}");
 s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&snap.document);
 }
 let path=dir.join(format!("checked-{file}"));storage::SaveTarget::new(path.clone()).unwrap().save(s.session.document(),storage::Fault::None).unwrap();
 let reopened=storage::open(&path).unwrap();assert_eq!(s.session.document(),&reopened);
 s.transport_action(2,72);assert!(s.playing);s.transport_action(2,72);assert!(!s.playing);
 println!("{file}: apply, undo/redo, both reflection choices, alpha input, fourteen slider edits and undos, save/reopen, play/pause ok");
 }
}

#[test]
#[ignore="Disposable vignette review still and editable title"]
fn review_vignette_ui() {
 use aetherflow_headless::{storage,session::Session};
 let dir=std::path::PathBuf::from(std::env::var_os("VIGNETTE_SCREEN_TEST").unwrap());
 let id=aetherflow_headless::effects::VIGNETTE_ID;
 aetherflow_headless::plugin_api::configure_external_effects_from_user_preferences().unwrap();
 assert!(aetherflow_headless::plugin_api::external_effect_is_enabled(id));
 for file in ["Still-Dry.afp","Title-Dry.afp"] {
 let mut s=studio();
 let d=storage::open(&dir.join(file)).unwrap();
 let id=d.composition().layers[0].id.clone();
 s.session=Session::new(d).unwrap();s.select_layer(&id);s.sync_fields();
 let before=s.session.snapshot();
 s.apply_effect_to_selection(aetherflow_headless::effects::VIGNETTE_ID);
 assert_eq!(s.session.document().composition().layers[0].effects.len(),1,"{}",s.status);
 s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&before.document);
 s.session.redo(s.session.revision()).unwrap();
 let ctx=egui::Context::default();
 let draw=|s:&mut Studio,events|draw_effects_with_height(s,&ctx,events,2400.);
 let click=|s:&mut Studio,p:egui::Pos2|{
 draw(s,vec![egui::Event::PointerMoved(p),button(p,true,false)]);
 draw(s,vec![button(p,false,false)]);
 draw(s,vec![])
 };
 draw(&mut s,vec![]);
 for key in ["intensity","angle_of_view","pin_highlights","centerx","centery","radius_pct","aspect","shape","feather","tilt"]{
 let snap=s.session.snapshot();
 let rect=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("plume-slider",key)))).unwrap_or_else(||panic!("Missing {key}"));
 let pt=rect.left_center()+egui::vec2(rect.width()*0.63,0.);
 click(&mut s,pt);
 let v=|doc:&aetherflow_headless::document::Document|doc.composition().layers[0].effects[0].params[key];
 assert_ne!(v(s.session.document()),v(&snap.document),"{key}");
 s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&snap.document);
 }
 let path=dir.join(format!("applied-{file}"));storage::SaveTarget::new(path.clone()).unwrap().save(s.session.document(),storage::Fault::None).unwrap();
 let reopened=storage::open(&path).unwrap();assert_eq!(s.session.document(),&reopened);
 s.transport_action(2,72);assert!(s.playing);s.transport_action(2,72);assert!(!s.playing);
 println!("{file}: apply, undo/redo, ten slider edits and undos, save/reopen, play/pause ok");
 }
}

#[test]
fn effect_clipboard_modifiers_and_layer_fallback(){
    let mut s=fixture_effects();
    let ctx=egui::Context::default();
    let draw=|s:&mut Studio,ev|draw_effects_with_height(s,&ctx,ev,2000.);
    let click=|s:&mut Studio,index:usize,command,shift|{
        draw(s,vec![]);
        let p=ctx.data(|d|d.get_temp::<egui::Pos2>(egui::Id::new(("stack-header",index,false)))).unwrap();
        let press=|pressed|egui::Event::PointerButton{pos:p,pressed,button:egui::PointerButton::Primary,modifiers:egui::Modifiers{command,shift,..Default::default()}};
        draw(s,vec![egui::Event::PointerMoved(p),press(true)]);
        draw(s,vec![press(false)]);
    };
    click(&mut s,2,false,false);
    click(&mut s,0,true,false);
    assert_eq!(s.authoring.effect_selection,[0,2].into_iter().collect());
    s.ux.hover_panel="Composition".into();
    s.copy_authoring_selection();
    assert_eq!(s.authoring.effect_clipboard.as_ref().unwrap().iter().map(|e|e.kind.as_str()).collect::<Vec<_>>(),["exposure","grayscale"]);
    click(&mut s,2,true,false);
    assert_eq!(s.authoring.effect_selection,[0].into_iter().collect());
    click(&mut s,0,false,true);
    assert_eq!(s.authoring.effect_selection,[0,1,2].into_iter().collect());
    s.select_with_modifiers(&s.selected.clone(),Default::default());
    s.ux.hover_panel="Effects".into();
    s.copy_authoring_selection();
    assert!(s.ux.clipboard.is_some() && s.authoring.effect_clipboard.is_none());
}

#[test]
fn effect_clipboard_solid_dialog_and_project_tree(){
    let mut s=studio();
    let ctx=egui::Context::default();
    let draw=|s:&mut Studio,events|{
        let mut out=ctx.run_ui(egui::RawInput{events,screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(840.,900.))),..Default::default()},|root|{
            egui::CentralPanel::default().show(root,|ui|s.project_contents(ui,&s.session.snapshot().document));
            s.solid_dialog(&ctx);
        });
        out.textures_delta.clear();
        out.shapes.into_iter().filter_map(|shape|if let egui::Shape::Text(t)=shape.shape{Some((t.galley.text().to_owned(),t.pos+egui::vec2(5.,6.)))}else{None}).collect::<std::collections::BTreeMap<_,_>>()
    };
    for _ in 0..2{
        let before=s.session.snapshot().document;
        s.dispatch("add",&ctx);
        let name=s.solid_draft.as_ref().unwrap().name.clone();
        for _ in 0..3{draw(&mut s,vec![]);}
        let p=draw(&mut s,vec![])["OK"];
        draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true,false)]);
        draw(&mut s,vec![button(p,false,false)]);
        assert!(s.solid_draft.is_none(),"{}",s.status);
        let id=s.layer().unwrap().source.unwrap();
        let after=s.session.snapshot().document;
        let f=aetherflow_headless::project_folders::project_folders(&after).unwrap();
        eprintln!("{name} {id} memberships {:?} {:?}",f.memberships,s.status);
        assert_eq!(f.folders.len(),1);
        assert_eq!(f.folders[0].name,"Assets");
        assert_eq!(f.memberships.get(&id),Some(&f.folders[0].id));
        let labels=draw(&mut s,vec![]);
        eprintln!("rows {:?}",labels.keys());
        assert!(labels[&name].x>labels["Assets"].x);
        s.history(false);assert_eq!(s.session.document(),&before);
        s.history(true);assert_eq!(s.session.document(),&after);
        s.ux.closed_folders.insert(f.folders[0].id.clone());
        assert!(!draw(&mut s,vec![]).contains_key(&name));
    }
}
#[test]
#[ignore]
fn clip_review()->Result<(),Box<dyn std::error::Error>>{
use aetherflow_headless::{
    capabilities::dispatch::*,
    document::{Document, Time, Track, Key},
    editor, effects, render,
    session::Session,
    storage,
};
use std::{fs, sync::atomic::AtomicBool};
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn frame(d: &Document, index: i64, divisor: u32) -> R<render::Image> {
    let flag = AtomicBool::new(false);
    let s = Session::new(d.clone())?;
    let ids = d
        .compositions
        .iter()
        .map(|c| c.id.clone())
        .collect::<Vec<_>>();
    let g = Grant::read_only(&s, &ids)?;
    Ok(preview_current(&s, &g, &ids[0], index, divisor, &flag)?
        .render(&flag)?
        .readback_image()?)
}
    let root=std::path::PathBuf::from(std::env::var("CLIP_SCREEN_TEST")?);
    aetherflow_headless::plugin_api::configure_external_effects_from_user_preferences()?;
    assert!(aetherflow_headless::plugin_api::external_effect_is_enabled(effects::VIGNETTE_ID));
    let mut s=studio();
    let mut doc=storage::open(&root.join("Moving Center.afp"))?;
    let src=&mut doc.composition_mut().layers[0];
    let mut target=src.clone();
    target.effects.clear();target.id="destination".into();target.name="Destination".into();
    src.name="Copy from here".into();src.visible=false;
    doc.composition_mut().layer_order.push(target.id.clone());
    doc.composition_mut().layers.push(target);
    s.session=Session::new(doc)?;s.select_layer("title-card");s.sync_fields();
    s.apply_effect_to_selection("rain_glass");
    let mut doc=s.session.snapshot().document;
    let src=&mut doc.composition_mut().layers[0];assert_eq!(src.effects.len(),2,"{}",s.status);
    let rain=&mut src.effects[1];
    rain.rain_inputs.insert("mask".into(),"pane-mask".into());
    rain.rain_inputs.insert("reflection".into(),"amber".into());
    rain.animation.insert("refraction".into(),Track{property:"refraction".into(),interpolation:"linear".into(),keys:[18.,61.,28.].into_iter().enumerate().map(|(i,v)|Key{time:Time::new(i as i64*35,24).unwrap(),value:serde_json::json!(v),tangents:None}).collect()});
    let mut disabled=effects::default_effect("invert");disabled.enabled=false;src.effects.push(disabled);
    editor::ensure_effect_ids(src);
    editor::feature(&mut doc,"color-effects.v1");editor::feature(&mut doc,"image-effects.v1");editor::feature(&mut doc,"effect-identities.v1");
    s.session=Session::new(doc.clone())?;s.select_layer("title-card");s.sync_fields();
    let save=|d:&Document,file:&str|->R<()>{
        let p=root.join(file);storage::SaveTarget::new(p.clone())?.save(d,storage::Fault::None)?;assert_eq!(storage::open(&p)?,*d);Ok(())
    };
    save(&doc,"Before.afp")?;
    let ctx=egui::Context::default();
    s.authoring.inline_effect_focus=true;
    s.authoring.effect_selection=[2,1,0].into_iter().collect();
    s.dispatch("copy",&ctx);
    assert!(s.authoring.effect_clipboard.is_some(),"{}",s.status);
    s.select_layer("amber");s.dispatch("paste",&ctx);
    assert_eq!(s.session.document(),&doc);assert!(s.status.contains("cannot be a destination"),"{}",s.status);
    s.select_layer("destination");
    let origin=s.authoring.effect_origin.as_ref().unwrap().clone();
    s.authoring.effect_origin.as_mut().unwrap().1="another".into();
    s.dispatch("paste",&ctx);assert_eq!(s.session.document(),&doc);assert!(s.status.contains("same composition"));
    s.authoring.effect_origin=Some(origin);
    let h=s.session.history().current;
    s.dispatch("paste",&ctx);
    assert_eq!(s.session.history().current,h+1,"{}",s.status);
    let pasted=s.session.snapshot().document;
    let source=&pasted.composition().layers[0].effects;
    let destination=&pasted.composition().layers.last().unwrap().effects;
    assert_eq!(source.len(),destination.len());
    for (a,b) in source.iter().zip(destination){
        assert!(b.id.is_some()&&a.id!=b.id);let mut copy=b.clone();copy.id=a.id.clone();assert_eq!(a,&copy);
        eprintln!("{} enabled={} tracks={} inputs={:?} {:?} -> {:?}",b.kind,b.enabled,b.animation.len(),b.rain_inputs,a.id,b.id);
    }
    s.history(false);assert_eq!(s.session.document(),&doc);
    s.history(true);assert_eq!(s.session.document(),&pasted);
    let mut edited=pasted.clone();
    edited.composition_mut().layers.last_mut().unwrap().effects[1].animation.get_mut("refraction").unwrap().keys[1].value=serde_json::json!(32.);
    s.replace_project(edited);
    assert_eq!(&s.session.document().composition().layers[0].effects,source);
    s.history(false);assert_eq!(s.session.document(),&pasted);
    save(&pasted,"Pasted.afp")?;
    let back=storage::open(&root.join("Pasted.afp"))?;
    let mut reference=doc.clone();reference.composition_mut().layers[0].visible=true;reference.composition_mut().layers.last_mut().unwrap().visible=false;
    for i in [0,35,70]{
        let a=frame(&doc,i,1)?;let b=frame(&back,i,1)?;let c=frame(&reference,i,1)?;
        let n=a.pixels.iter().zip(&b.pixels).filter(|(x,y)|x!=y).count();
        eprintln!("frame {i} changed {n}/{} vs dry, identical to source {}",b.pixels.len(),b.pixels==c.pixels);
        assert!(n>100);assert!(b.pixels==c.pixels);
        for (prefix,im) in [("Before",a),("Pasted",b)]{fs::write(format!("review/{prefix}-{i}.png"),render::png_bytes(&im)?)?;}
    }
    let ctx=egui::Context::default();
    s.dispatch("add",&ctx);
    let draft=s.solid_draft.take().unwrap();
    s.insert_plane_layer("solid",&draft.name,draft.size,draft.color.map(f64::from))?;
    s.dispatch("adjustment",&ctx);
    save(s.session.document(),"Generated.afp")?;
    Ok(())
}

#[test]
fn artist_project_footer_stays_bottom_and_does_not_repeat_selected_metadata() {
    let mut s = studio();
    let ctx = egui::Context::default();
    s.project_selection = s.session.document().composition().id.clone();
    let doc = s.session.snapshot().document;
    let duplicate = format!("{} × {} · {:.2} fps", doc.composition().width, doc.composition().height, doc.composition().fps.seconds());
    for size in [egui::vec2(220., 300.), egui::vec2(440., 720.), egui::vec2(220., 560.), egui::vec2(440., 280.)] {
        let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() }, |root| {
            egui::CentralPanel::default().show(root, |ui| s.project_contents(ui, &doc));
        });
        let (panel, footer, used) = ctx.data(|d| d.get_temp::<(Rect,Rect,Rect)>(egui::Id::new("project-footer-test"))).unwrap();
        assert!((panel.bottom() - footer.bottom()).abs() < 0.1);
        assert!(used.bottom() <= footer.bottom()+0.2 && footer.bottom()-used.bottom() < 3.0, "footer content {used:?}, footer {footer:?}");
        let labels = output.shapes.iter().filter_map(|shape| if let egui::Shape::Text(t) = &shape.shape { Some((t.galley.text().to_owned(),t.pos)) } else { None }).collect::<Vec<_>>();
        assert!(labels.iter().any(|(l,p)| l.contains("bit linear RGB") && p.y >= footer.top() && p.y <= footer.bottom()), "{size:?} {labels:?}");
        assert!(!labels.iter().any(|(l,_)| l=="Delete" || l==&duplicate));
        assert!(labels.iter().any(|(l,_)| l.starts_with("Composition ·")));
        output.textures_delta.clear();
    }
}

#[test]
fn artist_effect_clipboard_has_no_inline_paste_button_and_menu_paste_still_undoes() {
    let mut s=fixture_effects();
    let ctx=egui::Context::default();
    let source=s.selected.clone();
    s.authoring.effect_selection=[0,2].into_iter().collect();
    s.ux.hover_panel="Effects".into();
    s.dispatch("copy", &ctx);
    assert_eq!(s.authoring.effect_clipboard.as_ref().unwrap().len(),2);
    let target=s.session.document().composition().layers.iter().find(|l|l.id!=source).unwrap().id.clone();
    s.select_layer(&target);
    let before=s.session.snapshot().document;
    let labels=draw_effects(&mut s,&ctx,vec![]);
    assert!(!labels.contains_key("Paste Effect") && !labels.contains_key("Paste Effects"));
    s.ux.hover_panel="Effects".into();
    s.dispatch("paste",&ctx);
    let layer=s.layer().unwrap();
    assert_eq!(layer.effects.iter().map(|e|e.kind.as_str()).collect::<Vec<_>>(),["exposure","grayscale"]);
    assert!(layer.effects.iter().all(|e| e.id.is_some()));
    s.history(false);
    assert_eq!(before,s.session.snapshot().document);
}

#[test]
fn artist_cache_section_uses_shared_collapsible_header() {
    let mut s=fixture_effect_kinds(&["rain_glass"]);
    let ctx=egui::Context::default();
    let draw=|s:&mut Studio,events|draw_effects_with_height(s,&ctx,events,1500.);
    let labels=draw(&mut s,vec![]);
    assert!(labels.contains_key("Cache"));
    assert!(!labels.contains_key("Atmosphere cache"));
    let get=||ctx.data(|d|d.get_temp::<(egui::Pos2,bool)>(egui::Id::new(("plume-header","Cache",false)))).unwrap();
    let (p,open)=get(); assert!(!open);
    let before=s.session.snapshot().document;
    let click=|pressed|egui::Event::PointerButton{pos:p,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
    draw(&mut s,vec![egui::Event::PointerMoved(p),click(true)]);
    draw(&mut s,vec![click(false)]);
    let labels=draw(&mut s,vec![]);
    assert!(get().1);
    assert!(labels.contains_key("Frames") || labels.keys().any(|l|l.contains("AETHERFLOW_ATMOS_CACHE")));
    assert_eq!(before,s.session.snapshot().document);
}

#[test]
fn spotlight_inspector_edits_cone_and_feather_then_undo_and_reopen() {
    let mut s = studio();
    let ctx = egui::Context::default();
    s.dispatch("new_spotlight", &ctx);
    let before = s.session.snapshot();
    let draw = |s: &mut Studio, events| {
        let _ = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(520.,1000.))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| s.object_controls(ui));
        });
    };
    draw(&mut s,vec![]);
    for (index,text) in [(2,"84"),(3,"35")] {
        draw(&mut s,vec![]);
        let p = number_responses(&ctx)[index].rect.center();
        draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true,false)]);
        draw(&mut s,vec![button(p,false,false)]);
        draw(&mut s,vec![]);
        draw(&mut s,vec![egui::Event::Text(text.into())]);
        draw(&mut s,vec![number_key(egui::Key::Enter)]);
    }
    let light = s.layer().unwrap().light.unwrap();
    assert_eq!([light.cone_angle,light.cone_feather],[84.,35.]);
    let edited = s.session.snapshot();
    assert_eq!(edited.revision, before.revision+2);
    let reopened = aetherflow_headless::storage::parse_project(&edited.document.serialize().unwrap()).unwrap();
    assert_eq!(reopened,edited.document);
    s.history(false);
    s.history(false);
    assert_eq!(s.session.snapshot().document,before.document);
}

#[test]
fn area_inspector_edits_width_and_height_then_undo_and_reopen() {
    let mut s = studio();
    let ctx = egui::Context::default();
    s.dispatch("new_area_light", &ctx);
    let before = s.session.snapshot();
    let selected=s.selected.clone();s.select_layer(&selected);
    properties_layout::set_section_open_for_test(&ctx,&s.properties_scope(),properties_layout::Section::Transform,true);
    let time=Time::new(0,1).unwrap();
    let draw = |s: &mut Studio, events| {
        let _ = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(520.,1000.))),
            events, ..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| s.inspector_ui(ui));
        });
    };
    draw(&mut s,vec![]);
    for (index,text) in [(1,"84"),(2,"35")] {
        draw(&mut s,vec![]);
        let p = number_responses(&ctx)[index].rect.center();
        draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true,false)]);
        draw(&mut s,vec![button(p,false,false)]);
        draw(&mut s,vec![]);
        draw(&mut s,vec![egui::Event::Text(text.into())]);
        draw(&mut s,vec![number_key(egui::Key::Enter)]);
    }
    let light = s.layer().unwrap().light.unwrap();
    assert_eq!([light.area_width,light.area_height],[84.,35.]);
    let resolved=aetherflow_headless::scene_lights::resolved(s.session.document(),time).unwrap();
    let area=resolved[0].area.unwrap();
    let length=|v:[f64;3]|v.iter().map(|x|x*x).sum::<f64>().sqrt();
    assert!((length(area.u)-84.).abs()<1e-9 && (length(area.v)-35.).abs()<1e-9);
    assert_eq!(s.layer().unwrap().size,before.document.composition().layers.iter().find(|l|l.id==s.selected).unwrap().size,
        "native dimensions are not legacy inline placeholder size");
    let edited = s.session.snapshot();
    assert_eq!(edited.revision, before.revision+2);
    let reopened = aetherflow_headless::storage::parse_project(&edited.document.serialize().unwrap()).unwrap();
    assert_eq!(reopened,edited.document);
    s.history(false);
    s.history(false);
    assert_eq!(s.session.snapshot().document,before.document);
}


#[test]
fn area_shape_inspector_native_popup_edits_disk_and_diameter_in_one_undo_each(){
    use aetherflow_headless::scene_lights::AreaShape;
    let mut s=studio();let ctx=egui::Context::default();s.dispatch("new_area_light",&ctx);let selected=s.selected.clone();s.select_layer(&selected);
    let before=s.session.snapshot();properties_layout::set_section_open_for_test(&ctx,&s.properties_scope(),properties_layout::Section::Transform,true);
    let clock=std::cell::Cell::new(0.);
    let draw=|s:&mut Studio,events|{
        clock.set(clock.get()+0.04);
        let _=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(600.,1000.))),time:Some(clock.get()),events,..Default::default()},
            |root|{egui::CentralPanel::default().show(root,|ui|s.inspector_ui(ui));});
    };
    let position=|name:&str|ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(name))).unwrap().center();
    let click=|s:&mut Studio,p|{draw(s,vec![egui::Event::PointerMoved(p),button(p,true,false)]);draw(s,vec![button(p,false,false)]);};
    draw(&mut s,vec![]);draw(&mut s,vec![]);
    click(&mut s,position("test-area-shape-combo"));draw(&mut s,vec![]);click(&mut s,position("test-area-disk"));draw(&mut s,vec![]);
    assert_eq!(s.layer().unwrap().light.unwrap().area_shape,AreaShape::Disk);
    assert_eq!(s.session.revision(),before.revision+1);
    let p=number_responses(&ctx)[1].rect.center();click(&mut s,p);draw(&mut s,vec![]);
    draw(&mut s,vec![egui::Event::Text("84".into())]);draw(&mut s,vec![number_key(egui::Key::Enter)]);
    let light=s.layer().unwrap().light.unwrap();
    assert_eq!(light.area_width,84.);assert_eq!(light.effective_area_height(),84.);
    assert_eq!(s.session.revision(),before.revision+2);
    s.history(false);s.history(false);assert_eq!(s.session.document(),&before.document);
}

mod review26_modeling {
    use super::*;
    use aetherflow_headless::{
        self as af,
        geometry::{self, Geometry},
        profile_solid::Form,
        quad_model::{Face, Operation, Step},
    };

    #[derive(Clone, Copy)]
    enum Panel {
        Library,
        Inspector,
    }
    struct Pointer {
        ctx: egui::Context,
        panel: Panel,
    }
    impl Pointer {
        fn new(panel: Panel) -> Self {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|style| style.animation_time = 0.);
            Self { ctx, panel }
        }
        fn draw(&self, s: &mut Studio, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
            let size = match self.panel {
                Panel::Library => egui::vec2(1360., 960.),
                Panel::Inspector => egui::vec2(560., 1000.),
            };
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |root| match self.panel {
                    Panel::Library => s.node_editor(root),
                    Panel::Inspector => {
                        egui::CentralPanel::default().show(root, |ui| {
                            assert!(s.project_comp_properties(ui));
                        });
                    }
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|sh| match &sh.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect()
        }
        fn click(&self, s: &mut Studio, p: egui::Pos2) {
            self.draw(s, vec![egui::Event::PointerMoved(p)]);
            self.draw(s, vec![button(p, true, false)]);
            self.draw(s, vec![button(p, false, false)]);
        }
        fn label(&self, s: &mut Studio, name: &str) {
            self.draw(s, vec![]);
            let labels = self.draw(s, vec![]);
            let p = labels
                .iter()
                .rev()
                .find(|(v, _)| v == name)
                .unwrap_or_else(|| panic!("missing {name} in {labels:?}"))
                .1;
            self.click(s, p);
        }
        fn number(&self, s: &mut Studio, index: usize, value: &str) {
            self.draw(s, vec![]);
            self.draw(s, vec![]);
            let p = number_responses(&self.ctx)[index].rect.center();
            self.click(s, p);
            self.draw(s, vec![]);
            self.draw(s, vec![egui::Event::Text(value.into())]);
            self.draw(s, vec![number_key(egui::Key::Enter)]);
        }
    }

    #[test]
    fn modeling_library_pointer_add_select_and_undo() {
        for kind in [
            "curve_guide",
            "sweep_profile",
            "revolve_profile",
            "bevel_profile",
            "rounded_bevel_profile",
            "rounded_edge_cap_bevel_profile",
            "profile_extrude",
            "inset_face",
            "extrude_face",
            "smooth_subdivision",
            "fracture_chip",
            "edge_bevel",
            "surface_deform",
            "fractal_deform",
            "texture_displace",
            "fissure_groove",
            "directional_facet",
            "fracture_shoulder",
        ] {
            let mut s = studio();
            let ui = Pointer::new(Panel::Library);
            ui.draw(&mut s, vec![]);
            // The unified node library now deliberately nests Modeling
            // under the real 3D domain rather than a separate top-level tab.
            ui.label(&mut s, "3D");
            match kind{
                "smooth_subdivision"=>{},
                "curve_guide"=>ui.label(&mut s,"Objects & Profiles"),
                "surface_deform"|"fractal_deform"|"texture_displace"=>ui.label(&mut s,"Deformations"),
                "fracture_chip"|"fissure_groove"|"directional_facet"|"fracture_shoulder"=>{ui.label(&mut s,"Deformations");ui.label(&mut s,"Surface Details");},
                _=>ui.label(&mut s,"Operations"),
            }
            ui.draw(&mut s, vec![]);
            ui.draw(&mut s, vec![]);
            let actual_hit = || ui.ctx.data(|d| {
                d.get_temp::<(Rect, Rect)>(egui::Id::new((
                    "workflow-library-entry-hit-test", kind,
                )))
            }).unwrap_or_else(|| panic!("missing {kind}"));
            let (mut raw, mut hit) = actual_hit();
            // Real Library ScrollArea: scroll each hidden native card into
            // view, and let smooth wheel motion settle before using its hit.
            // A partial/moving rect must not select an adjacent card.
            let fully_visible = |r: Rect, h: Rect| h.is_positive()
                && (h.width() - r.width()).abs() < 0.5
                && (h.height() - r.height()).abs() < 0.5;
            for _ in 0..8 {
                if fully_visible(raw, hit) {
                    ui.draw(&mut s, vec![]);
                    ui.draw(&mut s, vec![]);
                    let (r,h)=actual_hit();
                    if r==raw && fully_visible(r,h) { raw=r;hit=h;break; }
                    raw=r;hit=h;
                }
                let hover=egui::pos2(raw.center().x, 460.);
                let delta=(460.-raw.center().y).clamp(-360.,360.);
                ui.draw(&mut s, vec![
                    egui::Event::PointerMoved(hover),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., delta),
                        modifiers: Default::default(),
                        phase: egui::TouchPhase::Move,
                    },
                ]);
                for _ in 0..18 {ui.draw(&mut s, vec![]);}
                (raw,hit)=actual_hit();
            }
            assert!(fully_visible(raw,hit), "native Library row {kind} remains clipped after actual scroll: {raw:?}, {hit:?}");
            let before = s.session.snapshot().document;
            let mut p=raw.center();
            let mut settled_hit=false;
            for _ in 0..12 {
                ui.draw(&mut s, vec![egui::Event::PointerMoved(p)]);
                let (r,h)=actual_hit();
                if fully_visible(r,h) && h.shrink(2.).contains(p) {
                    ui.draw(&mut s, vec![]);
                    let (r,h)=actual_hit();
                    if fully_visible(r,h) && h.shrink(2.).contains(p) {
                        settled_hit=true;
                        break;
                    }
                }
                p=r.center();
            }
            assert!(settled_hit,"native row {kind} not physically under pointer after hover: {:?}",actual_hit());
            let target = egui::pos2(485., 255.);
            ui.draw(&mut s, vec![egui::Event::PointerMoved(p)]);
            ui.draw(&mut s, vec![button(p, true, false)]);
            ui.draw(&mut s, vec![egui::Event::PointerMoved(target)]);
            ui.draw(&mut s, vec![]);
            ui.draw(&mut s, vec![button(target, false, false)]);
            let added = s.session.snapshot().document;
            let book = af::workflows::read(&added).unwrap();
            let n = book.workflows[0]
                .nodes
                .iter()
                .find(|n| n.kind == kind)
                .unwrap_or_else(|| panic!("missing {kind} after drop: {}", s.status));
            assert_eq!(s.authoring.nodes.workflows.selected.as_ref(), Some(&n.id));
            assert!(n.modeling.is_some());
            assert_eq!(n.modeling, af::modeling_nodes::defaults(kind));
            if kind=="curve_guide" {
                let item=n.item.as_ref().expect("Modeling curve is bound on creation");
                let curve=added.composition().layers.iter().find(|l|l.source.as_ref()==Some(item)).unwrap();
                assert_eq!(af::curve3d::get(&added,curve).unwrap(),af::curve3d::Curve::default());
                assert_eq!(s.selected,curve.id);
                assert!(af::mograph3d::guide(&added,added.composition(),&curve.id).is_some());
                assert_eq!(added.composition().layers.len(),before.composition().layers.len()+1);
                assert!(af::workflows::source_has_port(n,"Curve3D"));
                assert_eq!(af::document::Document::parse(&added.serialize().unwrap()).unwrap(),added);
            }else{assert_eq!(added.composition(), before.composition());}
            if matches!(kind,"inset_face"|"extrude_face") {
                assert_eq!(af::workflows::inputs(n),vec!["Geometry","Face Selection"]);
                assert_eq!(n.inputs,vec![None,None],"new optional selection defaults to embedded face controls");
                ui.label(&mut s, "Front");
                let edited = af::workflows::read(s.session.document()).unwrap();
                let node = edited.workflows[0]
                    .nodes
                    .iter()
                    .find(|v| v.id == n.id)
                    .unwrap();
                assert!(
                    matches!(&node.modeling, Some(af::modeling_nodes::Settings::InsetFace{faces:Some(faces),..}|af::modeling_nodes::Settings::ExtrudeFace{faces:Some(faces),..}) if faces.contains(&Face::Top)&&faces.contains(&Face::Front))
                );
                s.history(false);
                assert_eq!(s.session.document(), &added);
            }
            if kind=="fissure_groove"{
                ui.label(&mut s,"Planar cap (interior fissure)");
                let planar=s.session.document().clone();let book=af::workflows::read(&planar).unwrap();
                assert!(book.workflows[0].nodes.iter().any(|v|v.id==n.id&&matches!(&v.modeling,Some(af::modeling_nodes::Settings::StoneModifier{step}) if step.planar_fissure())));
                assert!(planar.required_features.iter().any(|f|f==af::stone_modifiers::PLANAR_FISSURE_FEATURE));
                assert_eq!(Document::parse(&planar.serialize().unwrap()).unwrap(),planar);
                s.history(false);assert_eq!(s.session.document(),&added);
                ui.label(&mut s,"Add branch");let edited=af::workflows::read(s.session.document()).unwrap();let node=edited.workflows[0].nodes.iter().find(|v|v.id==n.id).unwrap();
                assert!(matches!(&node.modeling,Some(af::modeling_nodes::Settings::StoneModifier{step:af::stone_modifiers::Step::FissureGroove{paths,..}}) if paths.len()==2));
                s.history(false);assert_eq!(s.session.document(),&added);
            }
            if let Some(label)=match kind{"fracture_chip"=>Some("Bypass Fracture / Chip"),"edge_bevel"=>Some("Bypass Edge Bevel"),"surface_deform"=>Some("Bypass Surface Deform"),"fissure_groove"=>Some("Bypass Fissure / Groove"),"fracture_shoulder"=>Some("Bypass Fracture Shoulder"),_=>None}{
                if kind=="edge_bevel"{ui.label(&mut s,"Options");}
                ui.label(&mut s,label);let edited=af::workflows::read(s.session.document()).unwrap();let node=edited.workflows[0].nodes.iter().find(|v|v.id==n.id).unwrap();
                use af::stone_modifiers::Step as S;assert!(matches!(&node.modeling,Some(af::modeling_nodes::Settings::StoneModifier{step:S::FractureChip{bypass:true,..}|S::EdgeBevel{bypass:true,..}|S::SurfaceDeform{bypass:true,..}|S::FissureGroove{bypass:true,..}|S::FractureShoulder{bypass:true,..}})));
                s.history(false);assert_eq!(s.session.document(),&added);
            }
            s.history(false);
            assert_eq!(s.session.document(), &before, "{kind}");
        }
    }

    #[test]
    fn attached_stone_graph_native_project_button_and_live_node_bypass(){
        use af::stone_modifiers::{Source,Stack,Step};
        let (d,shape,_)=af::shape_contents::create_item_layer_at(&af::editor::blank(),false,[0.,0.],[220.,150.]).unwrap();
        // Use a real certified source contour, not a mock graph.
        let (mut d,layer)=geometry::add_recipe(&d,Geometry::StoneModifiers(Stack{source:Source::Profile{shape,depth:65.},steps:vec![Step::chip(),Step::bevel()]})).unwrap();
        // Studio's normal open/replace lifecycle materializes inline sources.
        af::editor::materialize_sources(&mut d).unwrap();
        let asset=source(&d,&layer);
        let mut s=studio();s.session=Session::new(d.clone()).unwrap();s.ensure_selection();s.sync_fields();s.select_project_items(&asset,Default::default());
        let inspector=Pointer::new(Panel::Inspector);
        inspector.label(&mut s,"Create / Open Geometry Graph");
        let attached=s.session.document().clone();let id=af::modeling_nodes::source_workflow(&attached,&asset).unwrap();
        assert_eq!(s.authoring.nodes.workflows.active,id);
        assert!(s.authoring.nodes.open);
        assert_eq!(attached.compositions,d.compositions);assert_eq!(attached.assets,d.assets);
        let graph=af::workflows::read(&attached).unwrap().workflows.into_iter().find(|w|w.id==id).unwrap();
        assert_eq!(graph.nodes.len(),5);
        let bevel=graph.nodes.iter().find(|n|n.kind=="edge_bevel").unwrap().id.clone();
        s.authoring.nodes.workflows.selected=Some(bevel);
        let ui=Pointer::new(Panel::Library);
        ui.label(&mut s,"Options");ui.label(&mut s,"Bypass Edge Bevel");
        let edited=s.session.document().clone();
        assert!(matches!(recipe(&edited,&asset),Geometry::StoneModifiers(stack) if matches!(&stack.steps[1],Step::EdgeBevel{bypass:true,..})));
        assert_eq!(edited.compositions,attached.compositions);
        s.history(false);assert_eq!(s.session.document(),&attached);
        s.history(true);assert_eq!(s.session.document(),&edited);
        inspector.label(&mut s,"Open Geometry Graph");assert_eq!(s.session.document(),&edited);
        assert_eq!(s.authoring.nodes.workflows.active,id);
    }

    #[test]
    fn native_fractal_deform_amount_seed_pointer_live_geometry_and_undo(){
        use af::modeling_nodes::{self as m,Settings};
        let(mut d,l)=af::starter::default_cube().unwrap();
        let comp=d.composition().id.clone();let mut w=af::workflows::new_workflow("native-fractal-pointer","Native Fractal Deform");
        let mut base=af::workflows::new_node(&w,"object_layer");af::workflows::bind(&d,&mut base,&comp).unwrap();af::workflows::bind_object_layer(&d,&mut base,Some(&l)).unwrap();let source_id=base.id.clone();w.nodes.push(base);
        let mut n=af::workflows::new_node(&w,"fractal_deform");let op=n.id.clone();n.modeling=Some(Settings::FractalDeform{settings:af::fractal_deform::Settings{amount:1.2,frequency:1.5,..Default::default()}});n.inputs[0]=Some(af::workflows::Link{node:source_id,port:"Geometry".into()});w.nodes.push(n);
        let mut out=af::workflows::new_node(&w,"geometry_output");let sink=out.id.clone();out.inputs[0]=Some(af::workflows::Link{node:op.clone(),port:"Geometry".into()});w.nodes.push(out);
        af::workflows::store(&mut d,&af::workflows::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let d=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();let asset=source(&d,&l);
        let mut s=studio();s.session=Session::new(d.clone()).unwrap();s.ensure_selection();s.sync_fields();s.open_linked_workflow(&w.id,Some(&op)).unwrap();
        let ui=Pointer::new(Panel::Library);let labels=ui.draw(&mut s,vec![]);let opened=s.session.document().clone();
        assert!(labels.iter().any(|(l,_)|l=="Amount (px)"));assert!(labels.iter().any(|(l,_)|l=="Seed"));assert!(labels.iter().any(|(l,_)|l=="Octaves"));
        let e0=geometry::evaluate(&d,&recipe(&d,&asset),Time::new(0,1).unwrap()).unwrap();ui.number(&mut s,0,"2");
        let edited=s.session.document().clone();let settings=|d:&Document|{let b=af::workflows::read(d).unwrap();let n=b.workflows[0].nodes.iter().find(|n|n.id==op).unwrap();let Some(Settings::FractalDeform{settings})=&n.modeling else{panic!()};settings.clone()};
        assert_eq!(settings(&edited).amount,2.);assert_eq!(source(&edited,&l),asset);let e1=geometry::evaluate(&edited,&recipe(&edited,&asset),Time::new(0,1).unwrap()).unwrap();assert_ne!(e0.mesh.0,e1.mesh.0);assert_eq!(e0.mesh.1,e1.mesh.1);
        ui.number(&mut s,1,"99");let changed=s.session.document().clone();assert_eq!(settings(&changed).seed,99);assert_eq!(source(&changed,&l),asset);assert_eq!(Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        ui.label(&mut s,"High Detail");let dense=s.session.document().clone();assert!(settings(&dense).high_detail);
        assert!(dense.required_features.iter().any(|f|f==af::fractal_deform::HIGH_DETAIL_FEATURE));
        ui.number(&mut s,6,"4");let high=s.session.document().clone();assert_eq!(settings(&high).subdivisions,4);assert_eq!(source(&high,&l),asset);
        assert_eq!(geometry::evaluate(&high,&recipe(&high,&asset),Time::new(0,1).unwrap()).unwrap().mesh.1.len(),3072);
        assert_eq!(Document::parse(&high.serialize().unwrap()).unwrap(),high);
        s.history(false);assert_eq!(s.session.document(),&dense);s.history(false);assert_eq!(s.session.document(),&changed);
        s.history(false);assert_eq!(s.session.document(),&edited);s.history(false);assert_eq!(s.session.document(),&opened);
    }

    #[test]
    fn native_still_texture_displace_pointer_amount_live_owner_undo_and_reopen(){
        use af::modeling_nodes::{self as m,Settings};
        let(mut d,l)=af::starter::default_cube().unwrap();let raw=source(&d,&l);let comp=d.composition().id.clone();
        let path=std::env::temp_dir().join(format!("native-texture-displace-pointer-{}.png",std::process::id()));
        let im=af::render::Image{role:af::render::ImageRole::Color,width:32,height:32,time:Time::new(0,1).unwrap(),pixels:(0..1024).map(|i|{let v=(i%32)as f32/31.;[v,v,v,1.]}).collect()};
        std::fs::write(&path,af::export::image_bytes(&im,af::export::ImageFormat::Png8,None).unwrap()).unwrap();
        af::editor::feature(&mut d,"project-items.v1");af::editor::feature(&mut d,"media-sources.v1");
        d.assets.push(af::document::ProjectItem{id:"texture-displace-pointer-image".into(),name:"Height fixture".into(),kind:"image".into(),size:[32.;2],color_linear:[1.;4],path:Some(path.to_str().unwrap().into()),duration:None,path_geometry:None,shape:None,primitive:None});
        let mut w=af::workflows::new_workflow("native-texture-displace-pointer","Native Texture Displace");
        let mut base=af::workflows::new_node(&w,"object_layer");af::workflows::bind(&d,&mut base,&comp).unwrap();af::workflows::bind_object_layer(&d,&mut base,Some(&l)).unwrap();let source_id=base.id.clone();w.nodes.push(base);
        let mut image=af::workflows::new_node(&w,"project_source");af::workflows::bind(&d,&mut image,"texture-displace-pointer-image").unwrap();let image_id=image.id.clone();w.nodes.push(image);
        let mut n=af::workflows::new_node(&w,"texture_displace");let op=n.id.clone();n.modeling=Some(Settings::TextureDisplace{settings:af::texture_displace::Settings{amount:1.0,..Default::default()}});w.nodes.push(n);
        let out=af::workflows::new_node(&w,"geometry_output");let sink=out.id.clone();w.nodes.push(out);
        for(to,i,from,port)in[(&op,0,&source_id,"Geometry"),(&op,1,&image_id,"Layer"),(&sink,0,&op,"Geometry")]{af::workflows::connect_in_document(&d,&mut w,to,i,Some(af::workflows::Link{node:from.clone(),port:port.into()})).unwrap();}
        af::workflows::store(&mut d,&af::workflows::Book{version:1,workflows:vec![w.clone()]}).unwrap();let d=m::apply_object_layer_geometry(&d,&w.id,&sink).unwrap();let asset=source(&d,&l);assert_ne!(raw,asset);
        let mut s=studio();s.session=Session::new(d.clone()).unwrap();s.ensure_selection();s.sync_fields();s.open_linked_workflow(&w.id,Some(&op)).unwrap();
        let ui=Pointer::new(Panel::Library);let labels=ui.draw(&mut s,vec![]);let before=s.session.document().clone();assert!(labels.iter().any(|(l,_)|l=="Amount (px)"));assert!(labels.iter().any(|(l,_)|l=="Midlevel"));assert!(labels.iter().any(|(l,_)|l=="Subdivisions"));
        let a=geometry::evaluate(&before,&recipe(&before,&asset),Time::new(0,1).unwrap()).unwrap();ui.number(&mut s,0,"2");
        let after=s.session.document().clone();assert_eq!(source(&after,&l),asset);let b=geometry::evaluate(&after,&recipe(&after,&asset),Time::new(0,1).unwrap()).unwrap();assert_ne!(a.mesh.0,b.mesh.0);assert_eq!(a.mesh.1,b.mesh.1);assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
        s.history(false);assert_eq!(s.session.document(),&before);let _=std::fs::remove_file(path);
    }

    #[test]
    fn native_edge_bevel_amount_resolution_pointer_live_geometry_and_undo(){
        use af::stone_modifiers::{Source,Stack,Step};
        let(d,raw)=af::starter::default_cube().unwrap();
        let base=source(&d,&raw);
        let(mut d,layer)=geometry::add_recipe(&d,Geometry::StoneModifiers(Stack{source:Source::Cube{source:base},steps:vec![Step::EdgeBevel{id:"bevel".into(),width:8.,segments:1,profile:None,bypass:false}]})).unwrap();
        af::editor::materialize_sources(&mut d).unwrap();let asset=source(&d,&layer);
        let mut s=studio();s.session=Session::new(d.clone()).unwrap();s.ensure_selection();s.sync_fields();s.select_project_items(&asset,Default::default());
        let inspector=Pointer::new(Panel::Inspector);inspector.label(&mut s,"Create / Open Geometry Graph");
        let attached=s.session.document().clone();let id=af::modeling_nodes::source_workflow(&attached,&asset).unwrap();
        let graph=af::workflows::read(&attached).unwrap().workflows.into_iter().find(|w|w.id==id).unwrap();
        let bevel=graph.nodes.iter().find(|n|n.kind=="edge_bevel").unwrap().id.clone();s.authoring.nodes.workflows.selected=Some(bevel);
        let ui=Pointer::new(Panel::Library);let labels=ui.draw(&mut s,vec![]);
        assert!(labels.iter().any(|(l,_)|l=="Amount"));assert!(labels.iter().any(|(l,_)|l=="Resolution"));
        ui.number(&mut s,1,"5");
        let rounded=s.session.document().clone();
        assert!(matches!(recipe(&rounded,&asset),Geometry::StoneModifiers(stack) if matches!(&stack.steps[0],Step::EdgeBevel{width,segments:5,..} if *width==8.)));
        assert!(rounded.required_features.iter().any(|f|f==af::stone_modifiers::SEGMENTED_BEVEL_FEATURE));
        ui.number(&mut s,0,"12");
        let changed=s.session.document().clone();assert!(matches!(recipe(&changed,&asset),Geometry::StoneModifiers(stack) if matches!(&stack.steps[0],Step::EdgeBevel{width,segments:5,..} if *width==12.)));
        assert_eq!(changed.compositions,attached.compositions);
        let g=geometry::evaluate(&changed,&recipe(&changed,&asset),Time::new(0,1).unwrap()).unwrap();assert_eq!(g.mesh.1.len(),332);
        assert_eq!(af::document::Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        s.history(false);assert_eq!(s.session.document(),&rounded);s.history(false);assert_eq!(s.session.document(),&attached);
        s.history(true);s.history(true);assert_eq!(s.session.document(),&changed);
    }

    #[test]
    fn native_ordered_segmented_bevel_resolution_pointer_same_layer_and_undo(){
        use af::{workflows as wf,modeling_nodes as m,stone_modifiers::Step};
        let(mut d,l)=af::starter::default_cube().unwrap();let cid=d.composition().id.clone();
        let mut w=wf::new_workflow("ordered-pointer","Ordered bevel pointer");
        let mut source_node=wf::new_node(&w,"object_layer");wf::bind(&d,&mut source_node,&cid).unwrap();wf::bind_object_layer(&d,&mut source_node,Some(&l)).unwrap();let src=source_node.id.clone();w.nodes.push(source_node);
        let extrude=wf::new_node(&w,"extrude_face");let eid=extrude.id.clone();w.nodes.push(extrude);
        let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();bevel.modeling=Some(m::Settings::StoneModifier{step:Step::EdgeBevel{id:bid.clone(),width:8.,segments:1,profile:None,bypass:false}});w.nodes.push(bevel);
        let sink=wf::new_node(&w,"geometry_output");let oid=sink.id.clone();w.nodes.push(sink);
        for (to,from) in [(&eid,&src),(&bid,&eid),(&oid,&bid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let mut live=m::apply_object_layer_geometry(&d,&w.id,&oid).unwrap();af::editor::feature(&mut live,"composition-instances.v1");let asset=source(&live,&l);
        let mut s=studio();s.session=Session::new(live.clone()).unwrap();s.ensure_selection();s.sync_fields();
        let ui=Pointer::new(Panel::Library);ui.draw(&mut s,vec![]);
        s.authoring.nodes.workflows.active=w.id.clone();ui.draw(&mut s,vec![]);
        s.authoring.nodes.workflows.selected=Some(bid.clone());let labels=ui.draw(&mut s,vec![]);
        assert!(labels.iter().any(|(l,_)|l=="Resolution"));
        let before_edit=s.session.document().clone();
        ui.number(&mut s,1,"4");let changed=s.session.document().clone();
        assert!(matches!(recipe(&changed,&asset),Geometry::Cube{steps,..}if matches!(steps[1].op,af::quad_model::Operation::SegmentedBevel{segments:4,..})));
        assert_eq!(source(&changed,&l),asset);
        assert_eq!(af::document::Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        s.history(false);assert_eq!(s.session.document(),&before_edit);s.history(true);assert_eq!(s.session.document(),&changed);
    }

    #[test]
    fn native_ordered_segmented_smooth_resolution_pointer_same_layer_and_undo(){
        use af::{workflows as wf,modeling_nodes as m,stone_modifiers::Step};
        let(mut d,l)=af::starter::default_cube().unwrap();let cid=d.composition().id.clone();
        let mut w=wf::new_workflow("ordered-pointer","Ordered bevel pointer");
        let mut source_node=wf::new_node(&w,"object_layer");wf::bind(&d,&mut source_node,&cid).unwrap();wf::bind_object_layer(&d,&mut source_node,Some(&l)).unwrap();let src=source_node.id.clone();w.nodes.push(source_node);
        let extrude=wf::new_node(&w,"extrude_face");let eid=extrude.id.clone();w.nodes.push(extrude);
        let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();bevel.modeling=Some(m::Settings::StoneModifier{step:Step::EdgeBevel{id:bid.clone(),width:8.,segments:1,profile:None,bypass:false}});w.nodes.push(bevel);
        let smooth=wf::new_node(&w,"smooth_subdivision");let smid=smooth.id.clone();w.nodes.push(smooth);
        let sink=wf::new_node(&w,"geometry_output");let oid=sink.id.clone();w.nodes.push(sink);
        for (to,from) in [(&eid,&src),(&bid,&eid),(&smid,&bid),(&oid,&smid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let mut live=m::apply_object_layer_geometry(&d,&w.id,&oid).unwrap();af::editor::feature(&mut live,"composition-instances.v1");let asset=source(&live,&l);
        let mut s=studio();s.session=Session::new(live.clone()).unwrap();s.ensure_selection();s.sync_fields();
        let ui=Pointer::new(Panel::Library);ui.draw(&mut s,vec![]);
        s.authoring.nodes.workflows.active=w.id.clone();ui.draw(&mut s,vec![]);
        s.authoring.nodes.workflows.selected=Some(bid.clone());let labels=ui.draw(&mut s,vec![]);
        assert!(labels.iter().any(|(l,_)|l=="Resolution"));
        let before_edit=s.session.document().clone();
        ui.number(&mut s,1,"4");let changed=s.session.document().clone();
        assert!(matches!(recipe(&changed,&asset),Geometry::Cube{steps,..}if steps.len()==3&&matches!(steps[1].op,af::quad_model::Operation::SegmentedBevel{segments:4,..})));
        assert_eq!(source(&changed,&l),asset);
        assert_eq!(af::document::Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        s.history(false);assert_eq!(s.session.document(),&before_edit);s.history(true);assert_eq!(s.session.document(),&changed);
    }

    #[test]
    fn native_r66_taper_and_local_concave_resolution_pointer_same_layer_and_undo(){
        use af::{workflows as wf,modeling_nodes as m,stone_modifiers::Step};
        for concave in [false,true]{
        use af::quad_model::{Face,CapTransform};
        let(mut d,l)=af::starter::default_cube().unwrap();let cid=d.composition().id.clone();
        let mut w=wf::new_workflow("ordered-pointer","Ordered bevel pointer");
        let mut source_node=wf::new_node(&w,"object_layer");wf::bind(&d,&mut source_node,&cid).unwrap();wf::bind_object_layer(&d,&mut source_node,Some(&l)).unwrap();let src=source_node.id.clone();w.nodes.push(source_node);
        let mut extrude=wf::new_node(&w,"extrude_face");
        let caps=if concave{vec![CapTransform::identity(Face::Top,96.73854064941406),CapTransform::identity(Face::Left,113.74275207519531)]}else{vec![CapTransform{face:Face::Top,distance:120.56727695465088,scale:0.6848307251930237,roll:0.}]};
        extrude.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(caps.iter().map(|c|c.face).collect()),caps});let eid=extrude.id.clone();w.nodes.push(extrude);
        let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();bevel.modeling=Some(m::Settings::StoneModifier{step:Step::EdgeBevel{id:bid.clone(),width:1.5,segments:1,profile:None,bypass:false}});w.nodes.push(bevel);
        let mut smooth=wf::new_node(&w,"smooth_subdivision");smooth.modeling=Some(m::Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let smid=smooth.id.clone();w.nodes.push(smooth);
        let sink=wf::new_node(&w,"geometry_output");let oid=sink.id.clone();w.nodes.push(sink);
        for (to,from) in [(&eid,&src),(&bid,&eid),(&smid,&bid),(&oid,&smid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let mut live=m::apply_object_layer_geometry(&d,&w.id,&oid).unwrap();af::editor::feature(&mut live,"composition-instances.v1");let asset=source(&live,&l);
        let mut s=studio();s.session=Session::new(live.clone()).unwrap();s.ensure_selection();s.sync_fields();
        let ui=Pointer::new(Panel::Library);ui.draw(&mut s,vec![]);
        s.authoring.nodes.workflows.active=w.id.clone();ui.draw(&mut s,vec![]);
        s.authoring.nodes.workflows.selected=Some(bid.clone());let labels=ui.draw(&mut s,vec![]);
        assert!(labels.iter().any(|(l,_)|l=="Resolution"));
        let before_edit=s.session.document().clone();
        ui.number(&mut s,1,"4");let changed=s.session.document().clone();
        assert!(matches!(recipe(&changed,&asset),Geometry::Cube{steps,..}if steps.len()==3&&matches!(steps[1].op,af::quad_model::Operation::SegmentedBevel{segments:4,..})));
        assert_eq!(source(&changed,&l),asset);
        assert_eq!(af::document::Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        s.history(false);assert_eq!(s.session.document(),&before_edit);s.history(true);assert_eq!(s.session.document(),&changed);
        }
    }

    #[test]
    fn native_r67_transformed_adjacent_and_roll_resolution_pointer_same_layer_and_undo(){
        use af::{workflows as wf,modeling_nodes as m,stone_modifiers::Step};
        for roll in [0.,12.]{
        use af::quad_model::{Face,CapTransform};
        let(mut d,l)=af::starter::default_cube().unwrap();let cid=d.composition().id.clone();
        let mut w=wf::new_workflow("ordered-pointer","Ordered bevel pointer");
        let mut source_node=wf::new_node(&w,"object_layer");wf::bind(&d,&mut source_node,&cid).unwrap();wf::bind_object_layer(&d,&mut source_node,Some(&l)).unwrap();let src=source_node.id.clone();w.nodes.push(source_node);
        let mut extrude=wf::new_node(&w,"extrude_face");
        let caps=vec![CapTransform{face:Face::Top,distance:96.73854064941406,scale:0.7090341001749039,roll},CapTransform::identity(Face::Left,113.74275207519531)];
        extrude.modeling=Some(m::Settings::ExtrudeCaps{amount:48.,faces:Some(caps.iter().map(|c|c.face).collect()),caps});let eid=extrude.id.clone();w.nodes.push(extrude);
        let mut bevel=wf::new_node(&w,"edge_bevel");let bid=bevel.id.clone();bevel.modeling=Some(m::Settings::StoneModifier{step:Step::EdgeBevel{id:bid.clone(),width:1.5,segments:1,profile:None,bypass:false}});w.nodes.push(bevel);
        let mut smooth=wf::new_node(&w,"smooth_subdivision");smooth.modeling=Some(m::Settings::SmoothSubdivision{levels:1,smoothing:0.7,crease:0.2});let smid=smooth.id.clone();w.nodes.push(smooth);
        let sink=wf::new_node(&w,"geometry_output");let oid=sink.id.clone();w.nodes.push(sink);
        for (to,from) in [(&eid,&src),(&bid,&eid),(&smid,&bid),(&oid,&smid)]{wf::connect_in_document(&d,&mut w,to,0,Some(wf::Link{node:from.clone(),port:"Geometry".into()})).unwrap();}
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w.clone()]}).unwrap();
        let mut live=m::apply_object_layer_geometry(&d,&w.id,&oid).unwrap();af::editor::feature(&mut live,"composition-instances.v1");let asset=source(&live,&l);
        let mut s=studio();s.session=Session::new(live.clone()).unwrap();s.ensure_selection();s.sync_fields();
        let ui=Pointer::new(Panel::Library);ui.draw(&mut s,vec![]);
        s.authoring.nodes.workflows.active=w.id.clone();ui.draw(&mut s,vec![]);
        s.authoring.nodes.workflows.selected=Some(bid.clone());let labels=ui.draw(&mut s,vec![]);
        assert!(labels.iter().any(|(l,_)|l=="Resolution"));
        let before_edit=s.session.document().clone();
        ui.number(&mut s,1,"4");let changed=s.session.document().clone();
        assert!(matches!(recipe(&changed,&asset),Geometry::Cube{steps,..}if steps.len()==3&&matches!(steps[1].op,af::quad_model::Operation::SegmentedBevel{segments:4,..})));
        assert_eq!(source(&changed,&l),asset);
        assert_eq!(af::document::Document::parse(&changed.serialize().unwrap()).unwrap(),changed);
        s.history(false);assert_eq!(s.session.document(),&before_edit);s.history(true);assert_eq!(s.session.document(),&changed);
        }
    }

    #[test]
    fn curved_stone_native_graph_pointer_keeps_edited_source_and_order(){
        use af::stone_modifiers::{Source,Stack,Step};
        let (mut d,shape,_)=af::shape_contents::create_item_layer_at(&af::editor::blank(),false,[0.,0.],[300.,145.]).unwrap();
        let p=d.assets.iter_mut().find(|a|a.id==shape).unwrap().path_geometry.as_mut().unwrap();
        p.points=[[4.,4.],[292.,2.],[298.,138.],[2.,143.]].into_iter().flat_map(|p|[p;3]).collect();
        p.points[1]=[0.,15.];p.points[2]=[10.,1.];
        let stack=Stack{source:Source::Profile{shape:shape.clone(),depth:45.},steps:vec![
            Step::FractureChip{id:"chip".into(),seed:17,count:2,depth:5.,scale:1.,irregularity:0.6,front_only:true,focus:None,bypass:false},
            Step::EdgeBevel{id:"bevel".into(),width:3.,segments:1,profile:None,bypass:false}
        ]};
        let (mut d,layer)=geometry::add_recipe(&d,Geometry::StoneModifiers(stack)).unwrap();
        af::editor::materialize_sources(&mut d).unwrap();
        let original=d.assets.iter().find(|a|a.id==shape).unwrap().clone();
        let asset=source(&d,&layer);
        let mut s=studio();s.session=Session::new(d.clone()).unwrap();s.ensure_selection();s.sync_fields();s.select_project_items(&asset,Default::default());
        let inspector=Pointer::new(Panel::Inspector);inspector.label(&mut s,"Create / Open Geometry Graph");
        let attached=s.session.document().clone();let id=af::modeling_nodes::source_workflow(&attached,&asset).unwrap();
        let graph=af::workflows::read(&attached).unwrap().workflows.into_iter().find(|w|w.id==id).unwrap();
        assert_eq!(graph.nodes.len(),5);assert_eq!(graph.nodes[0].item.as_deref(),Some(shape.as_str()));
        let bevel=graph.nodes.iter().find(|n|n.kind=="edge_bevel").unwrap().id.clone();
        s.authoring.nodes.workflows.selected=Some(bevel);
        let ui=Pointer::new(Panel::Library);ui.label(&mut s,"Options");ui.label(&mut s,"Bypass Edge Bevel");
        let edited=s.session.document().clone();assert_eq!(edited.assets.iter().find(|a|a.id==shape).unwrap(),&original);
        assert!(matches!(recipe(&edited,&asset),Geometry::StoneModifiers(stack) if matches!(&stack.steps[1],Step::EdgeBevel{bypass:true,..})));
        assert_eq!(edited.compositions,attached.compositions);
        s.history(false);assert_eq!(s.session.document(),&attached);s.history(true);assert_eq!(s.session.document(),&edited);
    }

    fn source(d: &Document, layer: &str) -> String {
        d.composition()
            .layers
            .iter()
            .find(|l| l.id == layer)
            .unwrap()
            .source
            .clone()
            .unwrap()
    }
    fn recipe<'a>(d: &'a Document, id: &str) -> &'a Geometry {
        geometry::recipe(d.assets.iter().find(|a| a.id == id).unwrap()).unwrap()
    }
    fn inspector(case: &str) -> (Document, Document) {
        let (d, shape, _) = af::shape_contents::create_item_layer_at(
            &af::editor::blank(),
            false,
            [0., 0.],
            [80., 48.],
        )
        .unwrap();
        let (d, rail) = af::curve3d::create(&d).unwrap();
        let guide = source(&d, &rail);
        let name = d
            .assets
            .iter()
            .find(|a| a.id == guide)
            .unwrap()
            .name
            .clone();
        let (mut base, cube) = af::primitives::add(&d, "cube").unwrap();
        for l in &mut base.composition_mut().layers {
            l.visible = false;
        }
        let mut s = studio();
        s.session = Session::new(base.clone()).unwrap();
        s.ensure_selection();
        s.sync_fields();
        s.select_project_items(&shape, Default::default());
        let ui = Pointer::new(Panel::Inspector);
        if case!="cube" {
            // Project source modeling actions now live in the shared
            // Properties Modifiers card. Exercise its actual disclosure.
            ui.draw(&mut s,vec![]);
            let scope=s.project_item_scope(&shape);
            let (_,heading,_)=properties_layout::section_geometry(&ui.ctx,&scope,properties_layout::Section::Modifiers).unwrap();
            ui.click(&mut s,heading.center());
        }
        match case {
            "cube" => s.apply(vec![Command::ModelCube {
                source: source(&base, &cube),
                steps: vec![
                    Step {
                        id: "inset".into(),
                        op: Operation::Inset {
                            faces: vec![Face::Top],
                            amount: 0.25,
                        },
                    },
                    Step {
                        id: "extrude".into(),
                        op: Operation::Extrude {
                            faces: vec![Face::Top],
                            amount: 96.,
                        },
                    },
                    Step {
                        id: "smooth".into(),
                        op: Operation::Smooth {
                            levels: 2,
                            smoothing: 1.,
                            crease: 0.1,
                        },
                    },
                ],
            }]),
            "extrude" => ui.label(&mut s, "Extrude Shape to 3D"),
            _ => {
                ui.label(&mut s, "Model profile");
                match case {
                    "sweep" => {
                        ui.label(&mut s, &name);
                    }
                    "turn" => ui.label(&mut s, "Revolve around Y"),
                    "bevel" => ui.label(&mut s, "Bevel profile"),
                    "round" => ui.label(&mut s, "Rounded bevel profile"),
                    _ => unreachable!(),
                }
            }
        }
        let made = s.session.snapshot().document;
        let id = made
            .assets
            .iter()
            .find(|a| geometry::recipe(a).is_some())
            .unwrap_or_else(|| panic!("creation failed for {case}: {}", s.status))
            .id
            .clone();
        assert!(made
            .composition()
            .layers
            .iter()
            .any(|l| l.visible && l.scene_3d && l.source.as_ref() == Some(&id)));
        s.select_project_items(&id, Default::default());
        assert_eq!(s.project_selection, id);
        let ui = Pointer::new(Panel::Inspector);
        if case == "extrude" {
            ui.label(&mut s, "Set key");
            assert!(ui
                .draw(&mut s, vec![])
                .iter()
                .any(|(l, _)| l == "Remove depth key"));
            s.history(false);
            assert_eq!(s.session.document(), &made);
            s.select_project_items(&id, Default::default());
        }
        let (index, value) = match case {
            "sweep" => (1, "0.12"),
            "turn" => (1, "225"),
            "bevel" => (1, "9"),
            "round" => (2, "12"),
            "extrude" => (0, "110"),
            "cube" => (4, "0.8"),
            _ => unreachable!(),
        };
        ui.number(&mut s, index, value);
        let edited = s.session.snapshot().document;
        let time = Time::new(0, 1).unwrap();
        let g = recipe(&edited, &id);
        match g {
            Geometry::Solid(v) => {
                assert_eq!(v.shape, shape);
                match v.form {
                    Form::Fill=>panic!("Unexpected Fill in existing solid-controls fixture"),
                    Form::Sweep { scale, .. } => {
                        assert_eq!(case, "sweep");
                        assert_eq!(v.guide.as_ref(), Some(&guide));
                        assert_eq!(scale, 0.12);
                    }
                    Form::Revolve { degrees, .. } => {
                        assert_eq!(case, "turn");
                        assert_eq!(degrees, 225.);
                    }
                    Form::Bevel { width, .. } => {
                        assert_eq!(case, "bevel");
                        assert_eq!(width, 9.);
                    }
                    Form::RoundedBevel { corner_radius, .. } => {
                        assert_eq!(case, "round");
                        assert_eq!(corner_radius,12.);
                    }
                }
            }
            Geometry::Shape(p) => {
                assert_eq!(case, "extrude");
                assert_eq!(p.shape, shape);
                assert_eq!(p.depth_at(time).unwrap(), 110.);
            }
            Geometry::WaterSurface(_)|Geometry::VolumeToMesh(_)|Geometry::ProfileCollection(_)|Geometry::Boolean(_)|Geometry::Deform(_)|Geometry::StoneModifiers(_)|Geometry::CellTerraces(_)|Geometry::Remesh(_)|Geometry::MeshModifiers(_)=>panic!("unexpected live modifier in legacy fixture"),
            Geometry::Cube {
                source: parent,
                steps,
            } => {
                assert_eq!(parent, &source(&base, &cube));
                assert!(matches!(&steps[2].op,Operation::Smooth{crease,..} if *crease==0.8));
            }
        }
        let old = geometry::evaluate(&made, recipe(&made, &id), time).unwrap();
        let new = geometry::evaluate(&edited, g, time).unwrap();
        assert!(old.mesh.0 != new.mesh.0, "unchanged {case}");
        assert!(!new.mesh.1.is_empty() && new.mesh.1.len() <= 65536);
        let reopened = af::storage::parse_project(&edited.serialize().unwrap()).unwrap();
        assert_eq!(reopened, edited);
        s.history(false);
        assert_eq!(s.session.document(), &made);
        s.history(false);
        assert_eq!(s.session.document(), &base);
        (made, reopened)
    }
    #[test]
    fn modeling_inspector_pointer_create_edit_key_undo_reopen() {
        for case in ["extrude", "sweep", "turn", "bevel", "round", "cube"] {
            inspector(case);
        }
    }
    #[test]
    #[ignore = "exclusive native GPU slot"]
    fn modeling_inspector_pointer_native_frames() {
        let frame = |d: &Document| {
            af::render::at_time_gpu_cancelable(d, Time::new(0, 1).unwrap(), &|| false)
                .unwrap()
                .readback_image()
                .unwrap()
        };
        for case in ["extrude", "sweep", "turn", "bevel", "round", "cube"] {
            let (a, b) = inspector(case);
            let old = frame(&a);
            let new = frame(&b);
            assert!(
                new.pixels.iter().filter(|p| p[3] > 0.5).count() > 50,
                "empty {case}"
            );
            assert!(old.pixels != new.pixels, "unchanged frame for {case}");
            if let Some(dir) = std::env::var_os("AF_GEOMETRY_PROOFS") {
                std::fs::write(
                    std::path::PathBuf::from(dir).join(format!("studio-{case}.png")),
                    af::render::png_bytes(&new).unwrap(),
                )
                .unwrap();
            }
        }
    }
}

#[test]
fn spotlight_barn_door_inspector_toggle_edit_and_undo(){
    let mut s=studio();let ctx=egui::Context::default();s.dispatch("new_spotlight",&ctx);
    let before=s.session.snapshot();
    let draw=|s:&mut Studio,events|{
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(560.,1200.))),events,..Default::default()},|root|{
            egui::CentralPanel::default().show(root,|ui|s.object_controls(ui));
        });out.textures_delta.clear();out
    };
    draw(&mut s,vec![]);let out=draw(&mut s,vec![]);
    let point=out.shapes.iter().find_map(|shape|if let egui::Shape::Text(t)=&shape.shape{
        (t.galley.text()=="Barn doors").then_some(t.pos+t.galley.size()*0.5)
    }else{None}).expect("Barn doors toggle");
    draw(&mut s,vec![egui::Event::PointerMoved(point),button(point,true,false)]);
    draw(&mut s,vec![button(point,false,false)]);draw(&mut s,vec![]);
    assert!(s.layer().unwrap().light.unwrap().barn_doors.enabled);
    // Same real Number input path as the existing cone/feather test.
    for (i,text) in [(4,"45"),(5,"60"),(6,"25"),(7,"35"),(8,"7")]{
        draw(&mut s,vec![]);let p=number_responses(&ctx)[i].rect.center();
        draw(&mut s,vec![egui::Event::PointerMoved(p),button(p,true,false)]);
        draw(&mut s,vec![button(p,false,false)]);draw(&mut s,vec![]);
        draw(&mut s,vec![egui::Event::Text(text.into())]);draw(&mut s,vec![number_key(egui::Key::Enter)]);
    }
    let doors=s.layer().unwrap().light.unwrap().barn_doors;
    assert_eq!(doors,aetherflow_headless::scene_lights::BarnDoors{enabled:true,left:45.,right:60.,top:25.,bottom:35.,feather:7.});
    let layer=s.layer().unwrap();
    let props=workspace::timeline_properties(&layer,false);
    for p in ["lightBarnDoorLeft","lightBarnDoorRight","lightBarnDoorTop","lightBarnDoorBottom","lightBarnDoorFeather"]{assert!(props.contains(&p));}
    let edited=s.session.snapshot();assert_eq!(aetherflow_headless::storage::parse_project(&edited.document.serialize().unwrap()).unwrap(),edited.document);
    for _ in 0..6{s.history(false);}
    assert_eq!(s.session.snapshot().document,before.document);
}

#[test]
fn project_panel_offscreen_paint_preserves_visible_rows_and_selection() {
    let mut s = studio();
    let mut doc = s.session.snapshot().document;
    let comp = doc.composition().clone();
    for index in 0..300 {
        let mut copy = comp.clone();
        copy.id = format!("project-row-test-{index:03}");
        copy.name = format!("Dense Project row {index:03}");
        copy.layers.clear();
        doc.compositions.push(copy);
    }
    // This fixture tests widget layout only; no GPU request or project mutation.
    let mut measurements = vec![];
    for disable in [true, false] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("project-disable-paint-culling-test"), disable));
        s.project_selection.clear();
        s.ux.project_selected.clear();
        let draw = |s: &mut Studio| ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(340., 380.))),
            ..Default::default()
        }, |root| { egui::CentralPanel::default().show(root, |ui| s.project_contents(ui, &doc)); });
        let _ = draw(&mut s);
        let out = draw(&mut s);
        let rows = ctx.data(|d| d.get_temp::<Vec<String>>(egui::Id::new("project-painted-rows-test"))).unwrap();
        let total = s.ux.project_visible.clone();
        let shapes = out.shapes.len();
        let visible_text = out.shapes.iter().filter_map(|p| {
            if let egui::Shape::Text(t) = &p.shape {
                p.clip_rect.contains(t.pos).then(|| (t.galley.text().to_owned(), t.pos))
            } else { None }
        }).collect::<Vec<_>>();
        let ax_labels = out.platform_output.accesskit_update.as_ref().map(|update| update.nodes.len()).unwrap_or(0);
        measurements.push((rows.len(), total, shapes, visible_text, ax_labels));
    }
    let (all, full, whole_shapes, full_text, all_ax) = &measurements[0];
    let (painted, culled, painted_shapes, culled_text, culled_ax) = &measurements[1];
    assert!(*all >= 300 && *painted < 30, "{all} total / {painted} painted");
    assert_eq!(full, culled, "range-selection order must remain complete");
    assert_eq!(full_text, culled_text, "visible label geometry/content changed");
    assert_eq!(all_ax, culled_ax, "accessibility widget coverage changed");
    assert!(*painted_shapes < *whole_shapes);
    eprintln!("Project expanded rows {all}; painted {painted}; shapes {whole_shapes} -> {painted_shapes}; accessibility nodes {all_ax} -> {culled_ax}");
}

#[test]
fn timeline_groups_native_header_disclosure_drag_and_container_delete() {
    use aetherflow_headless::timeline_groups::{self,Edit};
    let mut s=studio();
    let mut doc=editor::blank();
    for _ in 0..3{doc=aetherflow_headless::primitives::add(&doc,"cube").unwrap().0;}
    s.session=Session::new(doc.clone()).unwrap();s.deselect_layers();
    let comp=doc.composition().id.clone();
    let ids=doc.composition().layer_order.clone();
    let id="timeline-group-ui".to_owned();
    s.session.apply(s.session.revision(),&[Command::TimelineGroup{composition:comp.clone(),edit:Edit::Create{id:id.clone(),name:"Folder".into(),layer_ids:vec![ids[0].clone(),ids[2].clone()]}}]).unwrap();
    let ctx=egui::Context::default();
    let draw=|s:&mut Studio,events|{let _=ctx.run_ui(egui::RawInput{
        screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,850.))),events,..Default::default()
    },|root|{let d=s.session.snapshot().document;egui::CentralPanel::default().show(root,|ui|s.timeline_panel(ui,&ctx,&d));});};
    let hit=|key:egui::Id|ctx.data(|d|d.get_temp::<Rect>(key)).unwrap().center();
    let click=|s:&mut Studio,p|{draw(s,vec![egui::Event::PointerMoved(p),button(p,true,false)]);draw(s,vec![button(p,false,false)]);draw(s,vec![]);};
    let drag=|s:&mut Studio,a,b|{draw(s,vec![egui::Event::PointerMoved(a),button(a,true,false)]);draw(s,vec![egui::Event::PointerMoved(b)]);draw(s,vec![button(b,false,false)]);draw(s,vec![]);};
    draw(&mut s,vec![]);draw(&mut s,vec![]);
    let toggle=hit(egui::Id::new(("timeline-group-disclosure",id.as_str())));
    click(&mut s,toggle);assert!(s.ux.timeline_groups_closed.contains(&(s.session.session_id(),id.clone())));
    let (_,_,rows)=ctx.data(|d|d.get_temp::<(f32,f32,Vec<(String,Rect,bool)>)>(egui::Id::new("dense-timeline-layout-witness"))).unwrap();
    assert!(!rows.iter().any(|(l,_,_)|l==&ids[0]||l==&ids[2]));
    click(&mut s,toggle);assert!(!s.ux.timeline_groups_closed.contains(&(s.session.session_id(),id.clone())));
    let g=hit(egui::Id::new(("timeline-group-header",id.as_str())));
    let source=hit(egui::Id::new(("timeline-group-layer-hit",ids[1].as_str())));
    drag(&mut s,source,g);
    assert!(timeline_groups::groups(s.session.document(),&comp).unwrap()[0].members.contains(&ids[1]),"{}",s.status);
    let source=hit(egui::Id::new(("timeline-group-layer-hit",ids[1].as_str())));
    let detach=hit(egui::Id::new("timeline-group-detach-target"));
    drag(&mut s,source,detach);
    assert!(!timeline_groups::groups(s.session.document(),&comp).unwrap()[0].members.contains(&ids[1]));
    assert_eq!(s.session.document().compositions,doc.compositions);
    let group=hit(egui::Id::new(("timeline-group-header",id.as_str())));
    click(&mut s,group);
    assert!(s.ux.selected_timeline_group.is_some());
    s.delete_selected_layers();
    assert_eq!(timeline_groups::groups(s.session.document(),&comp).unwrap().len(),1,"populated header Delete must not delete contents");
    assert_eq!(s.session.document().compositions,doc.compositions);
    s.session.apply(s.session.revision(),&[Command::TimelineGroup{composition:comp.clone(),edit:Edit::Move{layer_ids:vec![ids[0].clone(),ids[2].clone()],group_id:None}}]).unwrap();
    s.delete_selected_layers();
    assert!(timeline_groups::groups(s.session.document(),&comp).unwrap().is_empty());
    assert_eq!(s.session.document(),&doc);
}
