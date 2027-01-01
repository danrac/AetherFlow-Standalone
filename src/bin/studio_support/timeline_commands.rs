use super::*;
pub(super) const COMMANDS: &[(&str, &str, &str)] = &[
    ("time_zoom_in", "Timeline · Zoom in in time", "="),
    ("time_zoom_out", "Timeline · Zoom out in time", "-"),
    (
        "time_zoom_fit",
        "Timeline · Fit composition duration",
        "Shift+;",
    ),
    (
        "time_zoom_toggle",
        "Timeline · Toggle frame-level zoom",
        ";",
    ),
    (
        "time_center_playhead",
        "Timeline · Center playhead in time view",
        "D",
    ),
    (
        "time_toggle_modes_columns",
        "Timeline · Show Mode, Track Matte, Parent & Link",
        "F4",
    ),
    ("time_start", "Timeline · First frame", "Home"),
    ("time_end", "Timeline · Last frame", "End"),
    ("time_previous", "Timeline · Previous frame", "PageUp"),
    ("time_next", "Timeline · Next frame", "PageDown"),
    (
        "time_previous_ten",
        "Timeline · Back ten frames",
        "Shift+PageUp",
    ),
    (
        "time_next_ten",
        "Timeline · Forward ten frames",
        "Shift+PageDown",
    ),
    ("time_shift_layer_earlier", "Timeline · Move selected layers earlier 1 frame", "Alt+PageUp"),
    ("time_shift_layer_later", "Timeline · Move selected layers later 1 frame", "Alt+PageDown"),
    ("time_shift_layer_earlier_ten", "Timeline · Move selected layers earlier 10 frames", "Alt+Shift+PageUp"),
    ("time_shift_layer_later_ten", "Timeline · Move selected layers later 10 frames", "Alt+Shift+PageDown"),
    ("time_stack_select_edge_up", "Timeline · Select top layer", "Shift+Home"),
    ("time_stack_select_edge_down", "Timeline · Select bottom layer", "Shift+End"),
    ("time_layer_in", "Timeline · Go to selected layer in", "I"),
    ("time_layer_out", "Timeline · Go to selected layer out", "O"),
    (
        "time_key_previous",
        "Timeline · Previous selected-layer keyframe",
        "J",
    ),
    (
        "time_key_next",
        "Timeline · Next selected-layer keyframe",
        "K",
    ),
    ("time_work_in", "Timeline · Set work-area beginning", "B"),
    ("time_work_out", "Timeline · Set work-area end", "N"),
    ("time_move_in", "Timeline · Move layer in to playhead", "["),
    (
        "time_move_out",
        "Timeline · Move layer out to playhead",
        "]",
    ),
    (
        "time_trim_in",
        "Timeline · Trim layer in to playhead",
        "Alt+[",
    ),
    (
        "time_trim_out",
        "Timeline · Trim layer out to playhead",
        "Alt+]",
    ),
    (
        "time_nudge_left",
        "Layer · Nudge left 1 unit(s)",
        "ArrowLeft",
    ),
    (
        "time_nudge_left_ten",
        "Layer · Nudge left 10 unit(s)",
        "Shift+ArrowLeft",
    ),
    (
        "time_nudge_right",
        "Layer · Nudge right 1 unit(s)",
        "ArrowRight",
    ),
    (
        "time_nudge_right_ten",
        "Layer · Nudge right 10 unit(s)",
        "Shift+ArrowRight",
    ),
    ("time_nudge_up", "Layer · Nudge up 1 unit(s)", "ArrowUp"),
    (
        "time_nudge_up_ten",
        "Layer · Nudge up 10 unit(s)",
        "Shift+ArrowUp",
    ),
    (
        "time_nudge_down",
        "Layer · Nudge down 1 unit(s)",
        "ArrowDown",
    ),
    (
        "time_nudge_down_ten",
        "Layer · Nudge down 10 unit(s)",
        "Shift+ArrowDown",
    ),
    (
        "time_keys_earlier",
        "Keys · Move earlier 1 frame(s)",
        "Alt+ArrowLeft",
    ),
    (
        "time_keys_earlier_ten",
        "Keys · Move earlier 10 frame(s)",
        "Alt+Shift+ArrowLeft",
    ),
    (
        "time_keys_later",
        "Keys · Move later 1 frame(s)",
        "Alt+ArrowRight",
    ),
    (
        "time_keys_later_ten",
        "Keys · Move later 10 frame(s)",
        "Alt+Shift+ArrowRight",
    ),
    (
        "time_toggle_position",
        "Keys · Toggle position keyframe",
        if cfg!(target_os = "macos") {
            "Alt+P"
        } else {
            "Alt+Shift+P"
        },
    ),
    (
        "time_toggle_scale",
        "Keys · Toggle scale keyframe",
        if cfg!(target_os = "macos") {
            "Alt+S"
        } else {
            "Alt+Shift+S"
        },
    ),
    (
        "time_toggle_rotation",
        "Keys · Toggle rotation keyframe",
        if cfg!(target_os = "macos") {
            "Alt+R"
        } else {
            "Alt+Shift+R"
        },
    ),
    (
        "time_toggle_opacity",
        "Keys · Toggle opacity keyframe",
        if cfg!(target_os = "macos") {
            "Alt+T"
        } else {
            "Alt+Shift+T"
        },
    ),
    (
        "time_toggle_anchor",
        "Keys · Toggle anchor keyframe",
        if cfg!(target_os = "macos") {
            "Alt+A"
        } else {
            "Alt+Shift+A"
        },
    ),
    ("time_ease", "Keys · Easy Ease", "F9"),
    ("time_ease_in", "Keys · Easy Ease In", "Shift+F9"),
    ("time_ease_out", "Keys · Easy Ease Out",
        if cfg!(target_os = "macos") { "Command+Shift+F9" } else { "Ctrl+Shift+F9" }),
    ("time_graph", "Timeline · Toggle Graph Editor", "Shift+F3"),
    ("time_deselect", "Timeline · Deselect layers and keys", "F2"),
    (
        "time_deselect_keys",
        "Timeline · Deselect keyframes",
        "Shift+F2",
    ),
    (
        "time_stack_select_up",
        "Timeline · Select up",
        if cfg!(target_os = "macos") {
            "Command+ArrowUp"
        } else {
            "Ctrl+ArrowUp"
        },
    ),
    (
        "time_stack_select_down",
        "Timeline · Select down",
        if cfg!(target_os = "macos") {
            "Command+ArrowDown"
        } else {
            "Ctrl+ArrowDown"
        },
    ),
    (
        "time_stack_extend_up",
        "Timeline · Extend selection up",
        if cfg!(target_os = "macos") {
            "Command+Shift+ArrowUp"
        } else {
            "Ctrl+Shift+ArrowUp"
        },
    ),
    (
        "time_stack_extend_down",
        "Timeline · Extend selection down",
        if cfg!(target_os = "macos") {
            "Command+Shift+ArrowDown"
        } else {
            "Ctrl+Shift+ArrowDown"
        },
    ),
    (
        "time_stack_move_up",
        "Timeline · Move selected layers up",
        if cfg!(target_os = "macos") {
            "Command+Alt+ArrowUp"
        } else {
            "Ctrl+Alt+ArrowUp"
        },
    ),
    (
        "time_stack_move_down",
        "Timeline · Move selected layers down",
        if cfg!(target_os = "macos") {
            "Command+Alt+ArrowDown"
        } else {
            "Ctrl+Alt+ArrowDown"
        },
    ),
    (
        "time_stack_edge_up",
        "Timeline · Move selection to stack end up",
        if cfg!(target_os = "macos") {
            "Command+Alt+Shift+ArrowUp"
        } else {
            "Ctrl+Alt+Shift+ArrowUp"
        },
    ),
    (
        "time_stack_edge_down",
        "Timeline · Move selection to stack end down",
        if cfg!(target_os = "macos") {
            "Command+Alt+Shift+ArrowDown"
        } else {
            "Ctrl+Alt+Shift+ArrowDown"
        },
    ),
];
pub(super)fn new_command(id:&str)->bool{id.starts_with("layer_")||id.starts_with("time_shift_layer_")||matches!(id,"time_stack_select_edge_up"|"time_stack_select_edge_down")}
pub(super) fn binding(text: &str) -> Option<(egui::Key, bool, bool, bool, bool)> {
    let mut shift = false;
    let mut alt = false;
    let mut primary = false;
    let mut control = false;
    let parts: Vec<_> = text.split('+').map(str::trim).collect();
    let (last, modifiers) = parts.split_last()?;
    for m in modifiers {
        match m.to_ascii_lowercase().as_str() {
            "shift" if !shift => shift = true,
            "command" | "cmd" if cfg!(target_os = "macos") && !primary => primary = true,
            "ctrl" | "control" if !control => control = true,
            "alt" | "option" if !alt => alt = true,
            _ => return None,
        }
    }
    let key = egui::Key::from_name(last).or_else(|| {
        egui::Key::ALL
            .iter()
            .copied()
            .find(|k| k.name().eq_ignore_ascii_case(last))
    })?;
    if matches!(
        key,
        egui::Key::Delete
            | egui::Key::Backspace
            | egui::Key::Tab
            | egui::Key::Backtick
            | egui::Key::Escape
    ) {
        return None;
    }
    // Leave plain Space with playback and reserve other native accelerators.
    let mac_control = cfg!(target_os = "macos") && control;
    let primary = primary || (control && !mac_control);
    if (mac_control && (key != egui::Key::Space || primary))
        || (key == egui::Key::Space && (!(primary || mac_control) || alt))
        || (primary
            && !matches!(
                key,
                egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Space
            ) && !(shift && !alt && matches!(key,egui::Key::F9|egui::Key::F|egui::Key::G|egui::Key::H))
              && key!=egui::Key::Y && !(shift&&alt&&key==egui::Key::T))
    {
        return None;
    }
    Some((canonical_key(key, shift), shift, alt, primary, mac_control))
}

fn canonical_key(key: egui::Key, shift: bool) -> egui::Key {
    match (shift, key) {
        (true, egui::Key::Colon) => egui::Key::Semicolon,
        (true, egui::Key::Questionmark) => egui::Key::Slash,
        _ => key,
    }
}

pub(super) fn matches(text: &str, key: egui::Key, m: egui::Modifiers) -> bool {
    let mac_control = cfg!(target_os = "macos") && m.ctrl;
    binding(text)
        == Some((
            canonical_key(key, m.shift),
            m.shift,
            m.alt,
            m.command,
            mac_control,
        ))
}
impl Studio {
    pub(super) fn timeline_command(&mut self, action: &str) {
        if !matches!(
            self.ux.hover_panel.as_str(),
            "Timeline" | "Composition" | "Preview"
        ) {
            return;
        }
        if matches!(
            action,
            "time_zoom_in"
                | "time_zoom_out"
                | "time_zoom_fit"
                | "time_zoom_toggle"
                | "time_center_playhead"
                | "time_toggle_modes_columns"
        ) {
            if self.ux.hover_panel != "Timeline" {
                return;
            }
            let doc = self.session.snapshot().document;
            self.sync_timeline_view_context(&doc);
            let frames = editor::timeline_frames(&doc).unwrap_or(1).max(1) as f64;
            let zoom = self.time_view.zoom.max(1.);
            match action {
                "time_zoom_in" => self.set_timeline_zoom(&doc, zoom * 1.5),
                "time_zoom_out" => self.set_timeline_zoom(&doc, zoom / 1.5),
                "time_zoom_fit" => self.set_timeline_zoom(&doc, 1.),
                "time_zoom_toggle" => {
                    if zoom > 1. {
                        self.set_timeline_zoom(&doc, 1.);
                    } else {
                        self.set_timeline_zoom(&doc, frames);
                        self.time_view.start = (self.frame as f64).clamp(0., frames - 1.);
                    }
                }
                "time_center_playhead" => {
                    let (_, span) = self.timeline_view(&doc);
                    self.time_view.start = (self.frame as f64 - span / 2.).clamp(0., frames - span);
                }
                "time_toggle_modes_columns" => self.ux.show_modes = !self.ux.show_modes,
                _ => unreachable!(),
            }
            return;
        }
        if action.starts_with("time_ease")
            && (self.ux.hover_panel != "Timeline" || self.dialog_open()
                || self.authoring.selected_keys.is_empty())
        {
            return;
        }
        if action.starts_with("time_shift_layer_")&&(self.ux.hover_panel!="Timeline"||self.clip_drag.is_some()||self.key_drag.is_some()){return;}
        if !self.flush_fields() {
            return;
        }
        let doc = self.session.snapshot().document;
        let last = editor::timeline_frames(&doc).unwrap_or(1).max(1) - 1;
        let ids = self.selected_ids();
        self.playing = false;
        match action {
            a if a.starts_with("time_stack_") => {
                if self.ux.hover_panel != "Timeline" {
                    return;
                }
                let up = a.ends_with("_up");
                let order = &doc.composition().layer_order;
                if a.contains("_select_") || a.contains("_extend_") {
                    let next = if a.contains("_edge_"){if up{order.len().saturating_sub(1)}else{0}}else{match order.iter().position(|id| id == &self.selected) {
                        Some(i) if up => (i + 1).min(order.len().saturating_sub(1)),
                        Some(i) => i.saturating_sub(1),
                        None if up => 0,
                        None => order.len().saturating_sub(1),
                    }};
                    if let Some(id) = order.get(next) {
                        self.select_with_modifiers(
                            id,
                            egui::Modifiers {
                                shift: a.contains("_extend_"),
                                ..Default::default()
                            },
                        );
                        self.authoring.selected_keys.clear();
                    }
                } else if !ids.is_empty() {
                    if a.contains("_edge_") {
                        let mut value = order.clone();
                        value.sort_by_key(|id| {
                            if up {
                                ids.contains(id)
                            } else {
                                !ids.contains(id)
                            }
                        });
                        if &value != order {
                            let mut next=doc.clone();next.composition_mut().layer_order=value;let comp=next.composition().id.clone();
                            match aetherflow_headless::workflows::sync_timeline_input_order(&next,&comp){Ok(next)=>self.replace_project(next),Err(error)=>self.status=error}
                        }
                    } else {
                        self.move_selected_layers(up);
                    }
                }
            }
            "time_ease" | "time_ease_in" | "time_ease_out" => {
                if self.ux.hover_panel == "Timeline" && !self.dialog_open() {
                    use key_selection::KeyEaseAction;
                    self.ease_selected_keys(match action {
                        "time_ease_in" => KeyEaseAction::EaseIn,
                        "time_ease_out" => KeyEaseAction::EaseOut,
                        _ => KeyEaseAction::EasyEase,
                    });
                }
            }
            "time_graph" => {
                self.authoring.graph=!self.authoring.graph;
                if !self.authoring.graph{self.deselect_graph_handles();}
            }
            "time_deselect" => {
                self.deselect_layers();
                self.authoring.selected_keys.clear();
                self.deselect_graph_handles();
            }
            "time_deselect_keys" => {
                self.authoring.selected_keys.clear();
                self.deselect_graph_handles();
            }
            a if a.starts_with("time_keys_") && !self.authoring.selected_keys.is_empty() => {
                let step = if a.ends_with("_ten") { 10 } else { 1 };
                self.shift_selected_keys(if a.contains("earlier") { -step } else { step }, None);
            }
            a if a.starts_with("time_toggle_") => {
                self.toggle_shortcut_keys(a.trim_start_matches("time_toggle_"))
            }
            a if a.starts_with("time_nudge_") => {
                let step = if a.ends_with("_ten") { 10. } else { 1. };
                let delta = if a.contains("left") {
                    [-step, 0.]
                } else if a.contains("right") {
                    [step, 0.]
                } else if a.contains("up") {
                    [0., -step]
                } else {
                    [0., step]
                };
                self.nudge_shortcut_layers(delta);
            }
            "time_start" => self.frame = 0,
            "time_end" => self.frame = last,
            "time_previous" => self.frame = (self.frame - 1).max(0),
            "time_next" => self.frame = (self.frame + 1).min(last),
            "time_previous_ten" => self.frame = (self.frame - 10).max(0),
            "time_next_ten" => self.frame = (self.frame + 10).min(last),
            "time_layer_in" | "time_layer_out" => {
                let bounds = doc
                    .composition()
                    .layers
                    .iter()
                    .filter(|l| ids.contains(&l.id))
                    .map(|l| editor::clip_frames(&doc, l));
                let frame = if action == "time_layer_in" {
                    bounds.map(|(a, _)| a.ceil() as i64).min()
                } else {
                    bounds.map(|(_, b)| b.ceil() as i64 - 1).max()
                };
                if let Some(frame) = frame {
                    self.frame = frame.clamp(0, last);
                }
            }
            "time_key_previous" | "time_key_next" => {
                let fps = doc.composition().fps.seconds();
                let keys = doc
                    .composition()
                    .layers
                    .iter()
                    .filter(|layer| ids.is_empty() || ids.contains(&layer.id))
                    .flat_map(|layer| {
                        layer
                            .tracks
                            .iter()
                            .chain(layer.modifiers.iter().flat_map(|modifier| &modifier.tracks))
                            .chain(
                                layer
                                    .effects
                                    .iter()
                                    .flat_map(|effect| effect.animation.values()),
                            )
                    })
                    .flat_map(|track| &track.keys)
                    .map(|key| (key.time.seconds() * fps).round() as i64)
                    .filter(|frame| *frame >= 0 && *frame <= last);
                let frame = if action == "time_key_previous" {
                    keys.filter(|f| *f < self.frame).max()
                } else {
                    keys.filter(|f| *f > self.frame).min()
                };
                if let Some(frame) = frame {
                    self.frame = frame;
                }
            }
            "time_work_in" | "time_work_out" => {
                let (a, b) = timeline_layout::work_area(&doc);
                if action == "time_work_in" {
                    self.set_work_area(&doc, self.frame, b.max(self.frame));
                } else {
                    self.set_work_area(&doc, a.min(self.frame), self.frame);
                }
            }
            a if a.starts_with("time_shift_layer_") || matches!(a,"time_move_in" | "time_move_out" | "time_trim_in" | "time_trim_out") => {
                let result = (|| -> Result<Document, String> {
                    let mut next = doc.clone();
                    for id in &ids {
                        let layer = next
                            .composition()
                            .layers
                            .iter()
                            .find(|l| &l.id == id)
                            .ok_or("Selected layer missing")?;
                        let (a, b) = editor::clip_frames(&next, layer);
                        let (a, b) = (a.round() as i64, b.round() as i64);
                        let delta = match action {
                            "time_move_in" => self.frame - a,
                            "time_move_out" => self.frame + 1 - b,
                            a if a.starts_with("time_shift_layer_")=>{let n=if a.ends_with("_ten"){10}else{1};if a.contains("earlier"){-n}else{n}},
                            _ => 0,
                        };
                        let (first, end) = match action {
                            "time_trim_in" => (self.frame, b),
                            "time_trim_out" => (a, self.frame + 1),
                            _ => (a + delta, b + delta),
                        };
                        if first < 0 || end > last + 1 || first >= end {
                            return Err("The requested edit would put the layer outside the composition or leave an empty range".into());
                        }
                        let Command::ReplaceDocument { document } =
                            editor::set_clip(&next, id, first, end, delta)
                                .map_err(|e| e.to_string())?
                        else {
                            unreachable!()
                        };
                        next = document;
                    }
                    Ok(next)
                })();
                match result {
                    Ok(next) if !ids.is_empty() => self.replace_project(next),
                    Err(e) => self.status = e,
                    _ => (),
                }
            }
            _ => (),
        }
    }
}

impl Studio {
    fn toggle_shortcut_keys(&mut self, group: &str) {
        let doc = self.session.snapshot().document;
        let ids = self.selected_ids();
        let time = self.time();
        let mut targets = Vec::new();
        for layer in doc
            .composition()
            .layers
            .iter()
            .filter(|l| ids.contains(&l.id))
        {
            let channels: Vec<&str> = if layer.scene_3d && group != "opacity" {
                match group {
                    "position" => vec!["objectPositionX", "objectPositionY", "objectPositionZ"],
                    "rotation" => vec!["objectRotationX", "objectRotationY", "objectRotationZ"],
                    "scale" => vec!["objectScaleX", "objectScaleY", "objectScaleZ"],
                    _ => {
                        self.status = "3D anchor points do not support animation yet".into();
                        return;
                    }
                }
            } else if matches!(group, "position" | "scale") {
                let split = layer.tracks.iter().any(|t| {
                    t.property == format!("{group}X") || t.property == format!("{group}Y")
                });
                let combined = layer.tracks.iter().any(|t| t.property == group);
                if split || (!combined && !self.ux.prefs.combined_dimensions) {
                    if group == "position" {
                        vec!["positionX", "positionY"]
                    } else {
                        vec!["scaleX", "scaleY"]
                    }
                } else {
                    vec![group]
                }
            } else {
                vec![group]
            };
            for channel in channels {
                targets.push((layer, channel));
            }
        }
        if targets.is_empty() {
            return;
        }
        let remove = targets.iter().all(|(l, p)| {
            l.tracks
                .iter()
                .any(|t| t.property == *p && t.keys.iter().any(|k| k.time.compare(time).is_eq()))
        });
        let mut commands = Vec::new();
        for (layer, property) in targets {
            let result = if remove {
                editor::toggle_key(layer, property, time)
            } else {
                evaluate::value(layer, property, time)
                    .map(|v| vec![editor::property(layer, property, v, time, true)])
            };
            match result {
                Ok(c) => commands.extend(c),
                Err(e) => {
                    self.status = e.to_string();
                    return;
                }
            }
        }
        self.apply(commands);
    }
    fn nudge_shortcut_layers(&mut self, delta: [f64; 2]) {
        let doc = self.session.snapshot().document;
        let ids = self.selected_ids();
        let time = self.time();
        let mut commands = Vec::new();
        for layer in doc
            .composition()
            .layers
            .iter()
            .filter(|l| ids.contains(&l.id))
        {
            let mut parent = parenting::link(&doc, &layer.id).and_then(|p| p.parent);
            let mut inherits = false;
            while let Some(id) = parent {
                if ids.contains(&id) {
                    inherits = true;
                    break;
                }
                parent = parenting::link(&doc, &id).and_then(|p| p.parent);
            }
            if inherits {
                continue;
            }
            if layer.scene_3d {
                if !layer.spatial_coordinates && layer.camera.is_none() && layer.light.is_none() {
                    self.status = "Use the 3D handles for legacy layer coordinates".into();
                    return;
                }
                let Some(object) = evaluate::object_transform(layer, time).ok().flatten() else {
                    return;
                };
                for (axis, property) in ["objectPositionX", "objectPositionY"].iter().enumerate() {
                    if delta[axis] != 0. {
                        commands.push(editor::property(
                            layer,
                            property,
                            serde_json::json!(object.position[axis] + delta[axis]),
                            time,
                            false,
                        ));
                    }
                }
            } else {
                let result = (|| -> aetherflow_headless::Result<_> {
                    let p = evaluate::layer_values(layer, time)?.0;
                    let inverse = parenting::inverse(parenting::correction(&doc, layer, time)?)?;
                    let zero = parenting::point(inverse, [0., 0.]);
                    let moved = parenting::point(inverse, delta);
                    Ok(editor::property(
                        layer,
                        "position",
                        serde_json::json!([p[0] + moved[0] - zero[0], p[1] + moved[1] - zero[1]]),
                        time,
                        false,
                    ))
                })();
                match result {
                    Ok(c) => commands.push(c),
                    Err(e) => {
                        self.status = e.to_string();
                        return;
                    }
                }
            }
        }
        if !commands.is_empty() {
            self.apply(commands);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_toggles_nudges_and_graph_controls_preserve_selection_and_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.ux.hover_panel = "Timeline".into();
        s.frame = 12;
        let before = s.session.snapshot();
        let ids = s.selected_ids();
        s.timeline_command("time_toggle_opacity");
        let keyed = s.session.snapshot();
        let layer = s.layer().unwrap();
        assert!(layer
            .tracks
            .iter()
            .any(|t| t.property == "opacity" && t.keys.iter().any(|k| k.time == s.time())));
        assert_eq!(s.selected_ids(), ids);
        s.authoring
            .selected_keys
            .insert(key_selection::key_id(&layer.id, "opacity", s.time()));
        s.timeline_command("time_keys_later_ten");
        assert!(s
            .layer()
            .unwrap()
            .tracks
            .iter()
            .any(|t| t.property == "opacity"
                && t.keys.iter().any(|k| k.time == Time::new(22, 24).unwrap())));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, keyed.document);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
        let position = evaluate::layer_values(&s.layer().unwrap(), s.time())
            .unwrap()
            .0;
        s.timeline_command("time_nudge_right_ten");
        assert_eq!(
            evaluate::layer_values(&s.layer().unwrap(), s.time())
                .unwrap()
                .0,
            [position[0] + 10., position[1]]
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before.document);
        s.ux.hover_panel = "Project".into();
        s.timeline_command("time_nudge_right");
        assert_eq!(s.session.snapshot().document, before.document);
        s.ux.hover_panel = "Timeline".into();
        s.timeline_command("time_graph");
        assert!(s.authoring.graph);
        s.timeline_command("time_deselect");
        assert!(s.selected_ids().is_empty());
        assert!(s.authoring.selected_keys.is_empty());
    }
    #[test]
    fn three_dimensional_shortcuts_use_spatial_channels() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let (doc, id) =
            aetherflow_headless::primitives::add(&s.session.snapshot().document, "sphere").unwrap();
        s.replace_project(doc);
        s.select_layer(&id);
        s.ux.hover_panel = "Timeline".into();
        s.frame = 12;
        let base = s.layer().unwrap();
        let value = evaluate::object_transform(&base, s.time())
            .unwrap()
            .unwrap();
        s.timeline_command("time_toggle_position");
        assert_eq!(
            s.layer()
                .unwrap()
                .tracks
                .iter()
                .filter(|t| t.property.starts_with("objectPosition"))
                .count(),
            3
        );
        s.timeline_command("time_nudge_right");
        let next = s.layer().unwrap();
        assert_eq!(next.position, base.position);
        assert_eq!(
            evaluate::object_transform(&next, s.time())
                .unwrap()
                .unwrap()
                .position[0],
            value.position[0] + 1.
        );
        s.timeline_command("time_toggle_position");
        assert!(!s
            .layer()
            .unwrap()
            .tracks
            .iter()
            .any(|t| t.property.starts_with("objectPosition")));
    }
    #[test]
    fn stack_keyboard_selection_order_boundaries_and_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.ux.hover_panel = "Timeline".into();
        s.duplicate_selected_layers();
        let order = s
            .session
            .snapshot()
            .document
            .composition()
            .layer_order
            .clone();
        assert!(order.len() >= 3);
        s.select_layer(&order[0]);
        let revision = s.session.revision();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::ArrowUp,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        command: true,
                        mac_cmd: cfg!(target_os = "macos"),
                        ctrl: !cfg!(target_os = "macos"),
                        shift: true,
                        ..Default::default()
                    },
                }],
                ..Default::default()
            },
            |_| s.app_shortcuts(&ctx),
        );
        output.textures_delta.clear();
        assert_eq!(s.selected, order[1]);
        assert_eq!(s.selected_ids(), order[..2].iter().cloned().collect());
        assert_eq!(s.session.revision(), revision);
        s.timeline_command("time_stack_edge_up");
        let moved = s
            .session
            .snapshot()
            .document
            .composition()
            .layer_order
            .clone();
        assert_eq!(&moved[moved.len() - 2..], &order[..2]);
        assert_eq!(s.selected_ids(), order[..2].iter().cloned().collect());
        let at_edge = s.session.revision();
        s.timeline_command("time_stack_move_up");
        assert_eq!(s.session.revision(), at_edge);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(
            s.session.snapshot().document.composition().layer_order,
            order
        );
        s.timeline_command("time_stack_select_down");
        assert_eq!(s.selected_ids(), [order[0].clone()].into_iter().collect());
        s.timeline_command("time_stack_select_down");
        assert_eq!(s.selected, order[0]);
        s.ux.hover_panel = "NodeEditor".into();
        s.timeline_command("time_stack_select_up");
        assert_eq!(s.selected, order[0]);
    }
    #[test]
    fn bindings_accept_named_keys_and_option_alias_and_reject_reserved() {
        assert_eq!(binding("option+["), binding("Alt+["));
        assert_eq!(
            binding("shift+pageup"),
            Some((egui::Key::PageUp, true, false, false, false))
        );
        assert!(binding("Command+S").is_none());
        assert!(binding("Space").is_none());
        assert!(matches(
            "Ctrl+Space",
            egui::Key::Space,
            egui::Modifiers {
                ctrl: true,
                command: !cfg!(target_os = "macos"),
                ..Default::default()
            }
        ));
        assert!(!matches(
            "Ctrl+Space",
            egui::Key::Space,
            egui::Modifiers::NONE
        ));
        #[cfg(target_os = "macos")]
        assert!(!matches(
            "Ctrl+Space",
            egui::Key::Space,
            egui::Modifiers::MAC_CMD | egui::Modifiers::COMMAND
        ));
        let bindings: std::collections::BTreeSet<_> = ux::SHORTCUTS
            .iter()
            .chain(COMMANDS)
            .map(|(_, _, key)| format!("{:?}", binding(key).unwrap()))
            .collect();
        assert_eq!(bindings.len(), ux::SHORTCUTS.len() + COMMANDS.len());
    }
    #[test]
    fn timeline_commands_preserve_source_timing_keys_and_focus_and_undo() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.ux.hover_panel = "Timeline".into();
        let original = s.session.snapshot();
        s.frame = 47;
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::CloseBracket,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::ALT,
                }],
                ..Default::default()
            },
            |_| s.app_shortcuts(&ctx),
        );
        output.textures_delta.clear();
        s.frame = 12;
        s.timeline_command("time_trim_in");
        let trimmed = s.session.snapshot();
        let layer = s.layer().unwrap();
        assert_eq!(editor::clip_frames(&trimmed.document, &layer), (12., 48.));
        assert_eq!(
            layer.tracks,
            original
                .document
                .composition()
                .layers
                .iter()
                .find(|l| l.id == layer.id)
                .unwrap()
                .tracks
        );
        assert_eq!(
            layer.timing.as_ref().unwrap().start,
            Time::new(0, 1).unwrap()
        );
        // Moving keeps source offset and animation together.
        s.frame = 20;
        s.timeline_command("time_move_in");
        let moved = s.layer().unwrap();
        assert_eq!(
            editor::clip_frames(&s.session.snapshot().document, &moved),
            (20., 56.)
        );
        assert_eq!(
            moved.timing.as_ref().unwrap().start,
            Time::new(1, 3).unwrap()
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, trimmed.document);
        s.ux.hover_panel = "Node Editor".into();
        s.frame = 25;
        s.timeline_command("time_start");
        assert_eq!(s.frame, 25);
        s.ux.hover_panel = "Timeline".into();
        s.timeline_command("time_layer_out");
        assert_eq!(s.frame, 47);
        s.frame = 10;
        s.timeline_command("time_work_in");
        s.frame = 30;
        s.timeline_command("time_work_out");
        assert_eq!(
            timeline_layout::work_area(&s.session.snapshot().document),
            (10, 30)
        );
    }
}
