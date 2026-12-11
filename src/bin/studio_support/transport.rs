use super::*;
pub(super) fn consume_playback_space(ctx: &egui::Context) -> bool {
    ctx.input_mut(|input| {
        let mut pressed = false;
        input.events.retain(|event| {
            if let egui::Event::Key {
                key: egui::Key::Space,
                pressed: true,
                repeat,
                modifiers: egui::Modifiers::NONE,
                ..
            } = event
            {
                pressed |= !repeat;
                false
            } else {
                true
            }
        });
        pressed
    })
}

pub(super) fn playback_buttons(ui: &mut egui::Ui, playing: bool, play_label: &str) -> Option<u8> {
    let mut selected = None;
    for (icon, label, action) in [
        (icons::Icon::FirstFrame, "First frame", 0),
        (icons::Icon::PreviousFrame, "Previous frame", 1),
        (
            if playing {
                icons::Icon::Pause
            } else {
                icons::Icon::Play
            },
            play_label,
            2,
        ),
        (icons::Icon::NextFrame, "Next frame", 3),
        (icons::Icon::LastFrame, "Last frame", 4),
    ] {
        if icons::button(ui, icon, action == 2 && playing, label).clicked() {
            selected = Some(action);
        }
    }
    selected
}
impl Studio {
    pub(super) fn preview_transport(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.snapshot().document;
        let frames = editor::timeline_frames(&doc).unwrap_or(1);
        self.time_field(ui, &doc, frames);
        let width = ui.available_width().max(1.);
        ui.allocate_ui_with_layout(
            egui::vec2(width, 28.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let control_width = 5. * 23. + 72. + 5. * ui.spacing().item_spacing.x;
                ui.add_space(((ui.available_width() - control_width) * 0.5).max(0.));
                let play_label = if matches!(
                    self.cache_intent,
                    preview::CacheIntent::SpaceFillAndPlay { .. }
                ) {
                    "Stop playback and cache fill"
                } else if self.playing {
                    "Pause preview"
                } else {
                    "Play cached frames and fill cache"
                };
                if let Some(action) = playback_buttons(ui, self.playing, play_label) {
                    self.transport_action(action, frames);
                }
                let ram_active = matches!(
                    self.cache_intent,
                    preview::CacheIntent::RamFillAndPlay { .. }
                        | preview::CacheIntent::RamPlayCached { .. }
                );
                if ui
                    .add_sized(
                        [72., 24.],
                        egui::Button::new(if ram_active { "RAM ■" } else { "RAM ▶" })
                            .selected(ram_active),
                    )
                    .on_hover_text("RAM preview · Control+0 toggles cache fill and cached playback")
                    .clicked()
                {
                    self.toggle_ram_preview(&doc);
                }
            },
        );
        let (a, b) = timeline_layout::work_area(&doc);
        let status = match self.cache_intent {
            preview::CacheIntent::SpaceFillAndPlay { first, last } => format!(
                "Playing cached frames while filling · {} / {} frames",
                self.preview_cache.cached_count_in_range(first, last),
                last - first + 1
            ),
            preview::CacheIntent::RamFillAndPlay { first, last } => format!(
                "RAM preview filling · {} / {} frames · Control+0 to play cached frames",
                self.preview_cache.cached_count_in_range(first, last),
                last - first + 1
            ),
            preview::CacheIntent::RamPlayCached { first, last } => {
                format!("RAM preview · cached range {first}–{last} · Control+0 to stop")
            }
            preview::CacheIntent::Idle => format!(
                "Preview range: {} – {}",
                project_properties::frame_label(&doc, a),
                project_properties::frame_label(&doc, b)
            ),
        };
        ui.small(status);
    }
    pub(super) fn transport_action(&mut self, action: u8, frames: i64) {
        if action == 2 {
            self.toggle_cache_then_play();
        } else {
            self.playing = false;
            self.cache_intent = preview::CacheIntent::Idle;
            self.status = "Preview stopped".into();
            self.frame = match action {
                0 => 0,
                1 => (self.frame - 1).max(0),
                3 => (self.frame + 1).min(frames - 1),
                _ => frames - 1,
            };
        }
    }
    pub(super) fn toggle_cache_then_play(&mut self) {
        match self.cache_intent {
            preview::CacheIntent::SpaceFillAndPlay { .. } => {
                self.cache_intent = preview::CacheIntent::Idle;
                self.playing = false;
                self.preview_cache.warming = false;
                self.status = "Playback and active cache fill stopped".into();
                return;
            }
            _ if self.playing => {
                self.playing = false;
                self.cache_intent = preview::CacheIntent::Idle;
                self.status = "Playback paused".into();
                return;
            }
            _ => {}
        }
        let snap = self.session.snapshot();
        let doc = &snap.document;
        let (first, last) = timeline_layout::work_area(doc);
        let frame_count = last.saturating_sub(first).saturating_add(1).max(0) as usize;
        let divisor = preview::divisor(self.ux.prefs.preview_divisor);
        let estimated_bytes = preview::cache_range_bytes(
            doc.composition().width,
            doc.composition().height,
            divisor,
            first,
            last,
        )
        .unwrap_or(usize::MAX);
        let budget = self.ux.prefs.preview_cache_mib.clamp(256, 8192) * 1024 * 1024;
        let can_cache_entire_range =
            estimated_bytes <= budget && frame_count <= preview::MAX_FRAMES;
        self.frame = self.frame.clamp(first, last);
        if self.preview_cache.contains_range(first, last) {
            self.cache_intent = preview::CacheIntent::Idle;
            self.playing = true;
            self.play_start = Instant::now();
            self.play_frame = self.frame;
        } else {
            self.playing = true;
            self.cache_intent = preview::CacheIntent::SpaceFillAndPlay { first, last };
            self.preview_cache.warming = true;
            self.cache_cursor = self.frame;
            self.play_frame = self.frame;
            self.play_start = Instant::now();
            self.status = if can_cache_entire_range {
                "Playing the cached run; filling remaining work-area frames".into()
            } else {
                format!(
                    "Playing the cached run; work area exceeds cache capacity ({:.1} GiB needed, {:.1} GiB available)",
                    estimated_bytes as f64 / 1024_f64.powi(3),
                    budget as f64 / 1024_f64.powi(3),
                )
            };
        }
    }
    pub(super) fn finish_preview_cache_fill(&mut self, now: Instant) {
        match self.cache_intent {
            preview::CacheIntent::RamFillAndPlay { first, last }
                if self.preview_cache.contains_range(first, last) =>
            {
                self.cache_intent = preview::CacheIntent::RamPlayCached { first, last };
                self.frame = self.frame.clamp(first, last);
                self.play_frame = self.frame;
                self.play_start = now;
                self.preview_cache.warming = false;
                self.status = format!("Playing cached RAM range {first}–{last}");
            }
            preview::CacheIntent::SpaceFillAndPlay { first, last }
                if self.preview_cache.contains_range(first, last) =>
            {
                self.cache_intent = preview::CacheIntent::Idle;
                self.preview_cache.warming = false;
                self.status = "Work area cache complete; playback continues".into();
            }
            _ => {}
        }
    }

    pub(super) fn toggle_ram_preview(&mut self, doc: &Document) {
        let fill_range = match self.cache_intent {
            preview::CacheIntent::SpaceFillAndPlay { first, last }
            | preview::CacheIntent::RamFillAndPlay { first, last } => Some((first, last)),
            _ => None,
        };
        if let Some((first, last)) = fill_range {
            let cached = self.preview_cache.contiguous_span(first, last, self.frame);
            if let Some((first, last)) = cached {
                self.cache_intent = preview::CacheIntent::RamPlayCached { first, last };
                self.playing = true;
                self.frame = self.frame.clamp(first, last);
                self.play_frame = self.frame;
                self.play_start = Instant::now();
                self.status = format!("Playing cached RAM range {first}–{last}");
            } else {
                self.cache_intent = preview::CacheIntent::Idle;
                self.playing = false;
                self.status = "No contiguous RAM-cached range is ready yet".into();
            }
            self.preview_cache.warming = false;
            return;
        }
        if matches!(
            self.cache_intent,
            preview::CacheIntent::RamPlayCached { .. }
        ) {
            self.cache_intent = preview::CacheIntent::Idle;
            self.playing = false;
            self.preview_cache.warming = false;
            self.status = "RAM preview stopped".into();
            return;
        }
        let (first, last) = timeline_layout::work_area(doc);
        self.frame = self.frame.clamp(first, last);
        if self.preview_cache.contains_range(first, last) {
            self.cache_intent = preview::CacheIntent::RamPlayCached { first, last };
            self.playing = true;
            self.play_frame = self.frame;
            self.play_start = Instant::now();
            self.status = format!("Playing cached RAM range {first}–{last}");
            return;
        }
        // Reuse any frames already warmed by passive caching or previous
        // playback, then fill forward from this playhead.
        self.cache_cursor = self.frame;
        self.cache_intent = preview::CacheIntent::RamFillAndPlay { first, last };
        self.preview_cache.warming = true;
        self.playing = true;
        self.play_frame = self.frame;
        self.play_start = Instant::now();
        self.status = "RAM preview is filling from the playhead".into();
    }
    pub(super) fn timeline_tools(&mut self, ui: &mut egui::Ui, doc: &Document) {
        egui::Panel::bottom("timeline-icon-toolbar")
            .exact_size(29.)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    self.time_field(ui, doc, editor::timeline_frames(doc).unwrap_or(1));
                    ui.separator();
                    if icons::button(ui, icons::Icon::Graph, self.authoring.graph, "Graph Editor")
                        .clicked()
                    {
                        self.authoring.graph = !self.authoring.graph;
                    }
                    if icons::button(
                        ui,
                        icons::Icon::MotionBlur,
                        doc.composition().motion_blur.enabled,
                        "Global Motion Blur",
                    )
                    .clicked()
                    {
                        let mut d = self.session.snapshot().document;
                        d.composition_mut().motion_blur.enabled =
                            !d.composition().motion_blur.enabled;
                        editor::feature(&mut d, "motion-blur.v1");
                        self.replace_project(d);
                    }
                    if icons::button(
                        ui,
                        icons::Icon::Dimensions,
                        self.ux.prefs.combined_dimensions,
                        "Combined X/Y controls",
                    )
                    .clicked()
                    {
                        self.ux.prefs.combined_dimensions = !self.ux.prefs.combined_dimensions;
                    }
                    if icons::button(
                        ui,
                        icons::Icon::Modes,
                        self.ux.show_modes,
                        "Show Mode, Track Matte, and Parent & Link columns",
                    )
                    .clicked()
                    {
                        self.ux.show_modes = !self.ux.show_modes;
                    }
                    ui.separator();
                    ui.small(format!("{} cached", self.preview_cache.frame_count()))
                        .on_hover_text(
                            "Preview frames cache automatically · Edit → Purge All Caches",
                        );
                });
            });
    }
}

#[cfg(test)]
mod ram_completion_tests {
    use super::*;

    #[test]
    fn ram_fill_transitions_only_after_the_whole_range_is_ready() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let context = egui::Context::default();
        studio.cache_intent = preview::CacheIntent::RamFillAndPlay { first: 4, last: 5 };
        studio.playing = true;
        studio.preview_cache.warming = true;
        let now = Instant::now();
        for frame in 4..=5 {
            let texture = context.load_texture(
                "RAM completion fixture",
                egui::ColorImage::filled([1, 1], Color32::WHITE),
                Default::default(),
            );
            studio.preview_cache.insert(frame, texture);
            studio.finish_preview_cache_fill(now);
            assert_eq!(studio.preview_cache.warming, frame == 4);
        }
        assert_eq!(
            studio.cache_intent,
            preview::CacheIntent::RamPlayCached { first: 4, last: 5 }
        );
        assert_eq!(studio.play_frame, 4);
        assert!(studio.playing);
    }
}
