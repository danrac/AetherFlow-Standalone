use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RenderActivityQuality {
    Fixed,
    Proxy,
    Refine,
    Authored,
    FastSettled,
    LayoutSettled,
}
impl RenderActivityQuality {
    pub(super) fn tooltip(self)->&'static str{
        match self{
            Self::Fixed=>"Fixed-quality preview · rendering",
            Self::Proxy=>"Interactive proxy · reduced preview quality",
            Self::Refine=>"Refinement · increased preview quality",
            Self::Authored=>"Authored preview quality · rendering",
            Self::FastSettled=>"Fast Preview · selected resolution · non-exact",
            Self::LayoutSettled=>"Layout · selected resolution · geometry inspection",
        }
    }
    pub(super) fn stripe(self) -> Color32 {
        // Neutral for fixed work. Red-orange proxy, yellow refinement, green authored.
        // Stage, not a guessed percentage or promise of native raster size.
        match self {
            Self::Fixed => Color32::from_rgb(106,124,141),
            Self::Proxy => Color32::from_rgb(196,103,66),
            Self::Refine => Color32::from_rgb(201,175,82),
            Self::Authored|Self::FastSettled|Self::LayoutSettled => Color32::from_rgb(96,177,111),
        }
    }
}
/// Paint-only indeterminate activity, never a progress percentage.  No
/// interaction or layout allocation, and no timer/repaint while idle.
pub(super) fn viewer_render_activity(painter: &egui::Painter, viewport: Rect, pending: bool) {
    if pending { viewer_render_activity_at_quality(painter,viewport,RenderActivityQuality::Fixed); }
}
pub(super) fn viewer_render_activity_at_quality(painter: &egui::Painter, viewport: Rect, quality: RenderActivityQuality) {
    let visible = viewport.intersect(painter.clip_rect());
    if !visible.is_positive() || visible.height() < 4. { return; }
    let strip = Rect::from_min_max(egui::pos2(visible.left(), visible.bottom() - 3.), visible.right_bottom());
    let painter = painter.with_clip_rect(strip);
    painter.rect_filled(strip, 0., Color32::from_rgb(43, 49, 56));
    // One bounded paint pass at 12 Hz; do not drive the GPU worker clock.
    let spacing = (strip.width() / 128.).max(9.);
    let phase = painter.ctx().input(|i| (i.time * 24.).rem_euclid(f64::from(spacing)) as f32);
    let mut x = strip.left() - spacing + phase;
    while x <= strip.right() + spacing {
        painter.line_segment([egui::pos2(x, strip.bottom()), egui::pos2(x + 3., strip.top())],
            egui::Stroke::new(1.5, quality.stripe()));
        x += spacing;
    }
    painter.ctx().request_repaint_after(std::time::Duration::from_millis(84));
}

pub(super) struct ViewerChrome {
    pub clock: Rect,
    pub range: Rect,
    /// Existing inspection controls, dedicated full-width lower toolbar.
    pub left: Rect,
    /// Transport controls centered in the whole panel, not the residual tool lane.
    pub right: Rect,
    pub ruler: Rect,
    pub content: Rect,
}
pub(super) fn viewer_chrome(ui: &egui::Ui) -> ViewerChrome {
    viewer_chrome_rect(ui.available_rect_before_wrap().intersect(ui.clip_rect()))
}
fn viewer_chrome_rect(available: Rect) -> ViewerChrome {
    let bottom = available.bottom();
    let transport_top = (bottom - 82.).max(available.top());
    let transport_end = (transport_top + 26.).min(bottom);
    let tools_end = (transport_end + 30.).min(bottom);
    let center_width = available.width().max(0.).min(110.);
    let center_left = available.center().x-center_width*0.5;
    let center_right = available.center().x+center_width*0.5;
    let cell = |l,r,t,b| Rect::from_min_max(egui::pos2(l,t),egui::pos2(r,b));
    ViewerChrome {
        clock:cell(available.left(),center_left,transport_top,transport_end),
        right:cell(center_left,center_right,transport_top,transport_end),
        range:cell(center_right,available.right(),transport_top,transport_end),
        left:cell(available.left(),available.right(),transport_end,tools_end),
        ruler:cell(available.left(),available.right(),tools_end,bottom),
        content:cell(available.left(),available.right(),available.top(),transport_top),
    }
}
pub(super) fn chrome_cell(parent: &mut egui::Ui, id: &str, rect: Rect, rtl: bool) -> egui::Ui {
    let layout = if rtl { egui::Layout::right_to_left(egui::Align::Center) }
        else { egui::Layout::left_to_right(egui::Align::Center) };
    let mut ui = parent.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect).layout(layout));
    ui.set_clip_rect(rect);
    ui.painter().rect_filled(rect, 0., ui.visuals().panel_fill);
    ui
}
pub(super) fn inline_viewer_tools(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    // Reserve a thin physical lane under the button row. Floating scroll bars
    // expand over controls on hover and steal clicks in narrow viewer docks.
    ui.scope(|ui| {
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.floating = false;
        scroll.bar_width = 3.;
        scroll.bar_inner_margin = 1.;
        scroll.bar_outer_margin = 1.;
        scroll.handle_min_length = 12.;
        scroll.content_margin = egui::Margin::ZERO;
        egui::ScrollArea::horizontal()
            .id_salt("viewer-inline-tools")
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .max_height(29.)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.5;
                    add(ui);
                });
            });
    });

}
pub(super) fn source_display_buttons(ui: &mut egui::Ui, rulers: &mut bool, thirds: &mut bool) {
    if icons::viewer_tool_button(ui, icons::Icon::Ruler, *rulers, "Rulers").clicked() { *rulers = !*rulers; }
    if icons::viewer_tool_button(ui, icons::Icon::Guides, *thirds, "Rule-of-thirds guides").clicked() { *thirds = !*thirds; }
}
pub(super) fn viewer_timecode(frame:i64,fps:f64)->String {
    let fps=fps.round().max(1.) as i64;
    let seconds=frame.max(0)/fps;
    format!("{:02}:{:02}:{:02}:{:02}",seconds/3600,seconds/60%60,seconds%60,frame.max(0)%fps)
}
pub(super) fn viewer_clock(ui: &mut egui::Ui, frame: i64, fps: f64) -> egui::Response {
    let timecode=viewer_timecode(frame,fps);
    let label=format!("{timecode}  {frame}");
    let width=ui.available_width().max(0.);
    let shown=if width<105. {timecode} else {label.clone()};
    ui.add_sized([width,21.],egui::Label::new(egui::RichText::new(shown).monospace()).truncate())
        .on_hover_text(format!("Current {label}"))
}
pub(super) fn viewer_range(ui:&mut egui::Ui,first:i64,last:i64,fps:f64) {
    let a=viewer_timecode(first,fps);let b=viewer_timecode(last,fps);
    let full=format!("In {a} · Out {b}");
    let width=ui.available_width().max(0.);
    let shown=if width<165. {format!("{first}–{last}")}else{full.clone()};
    ui.add_sized([width,21.],egui::Label::new(egui::RichText::new(shown).monospace()).truncate())
        .on_hover_text(format!("{full} (inclusive frames {first}–{last})"));
}
pub(super) fn viewer_playback_buttons(ui: &mut egui::Ui, playing: bool, label: &str) -> Option<u8> {
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 1.5;
        ui.add_space(((ui.available_width()-106.)*0.5).max(0.));
        playback_buttons_with_size(ui, playing, label, true)
    }).inner
}
pub(super) fn viewer_thirds(ui: &egui::Ui, viewport: Rect, image: Rect, enabled: bool, stroke: egui::Stroke) {
    if !enabled { return; }
    let paint = ui.painter().with_clip_rect(viewport.intersect(ui.clip_rect()));
    for fraction in [1. / 3., 2. / 3.] {
        paint.vline(image.left() + image.width() * fraction, image.y_range(), stroke);
        paint.hline(image.x_range(), image.top() + image.height() * fraction, stroke);
    }
}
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
    playback_buttons_with_size(ui, playing, play_label, false)
}
fn playback_buttons_with_size(ui: &mut egui::Ui, playing: bool, play_label: &str, compact: bool) -> Option<u8> {
    let mut selected = None;
    let buttons = [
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
    ];
    for i in 0..buttons.len() {
        let (icon, label, action) = buttons[if ui.layout().prefer_right_to_left() { buttons.len() - 1 - i } else { i }];
        let button = if compact { icons::viewer_tool_button } else { icons::button };
        let response=button(ui, icon, action == 2 && playing, label);
        #[cfg(test)]
        ui.data_mut(|d|d.insert_temp(egui::Id::new(("viewer-transport-button",label)),response.rect));
        if response.clicked() {
            selected = Some(action);
        }
    }
    selected
}
impl Studio {
    pub(super) fn preview_transport(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.shared_document();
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
                    "Play in real time (may skip uncached frames)"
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
            self.toggle_realtime_preview();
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
    pub(super) fn toggle_realtime_preview(&mut self) {
        if self.playing {
            self.playing=false;
            self.cache_intent=preview::CacheIntent::Idle;
            self.status="Playback paused".into();
        } else {
            let (first,last)=timeline_layout::work_area(self.session.document());
            self.frame=self.frame.clamp(first,last);
            self.play_frame=self.frame;
            self.play_start=Instant::now();
            self.cache_intent=preview::CacheIntent::Idle;
            self.playing=true;
            self.status="Real-time preview · uncached frames may be skipped".into();
        }
    }
    pub(super) fn toggle_cache_then_play(&mut self) {
        // Eligible 3D preview must use the interactive transport
        // route, including Active Camera. Space's authored cache-fill route
        // otherwise disables the adaptive scheduler and renders Full.
        // Explicit RAM-preview controls keep their existing cache behavior.
        let adaptive_live_3d=!self.alpha.item_view && !self.smart_viewer_is_node()
            && render::adaptive_native_3d_supported(self.session.document());
        if self.editor_view().is_some() || adaptive_live_3d || self.viewport_layout_for_document(self.session.document()) || self.viewport_hardware_for_document(self.session.document()) {
            if self.cache_intent!=preview::CacheIntent::Idle{
                self.cache_intent=preview::CacheIntent::Idle;
                self.playing=false;self.preview_cache.warming=false;
                self.status="Playback and active cache fill stopped".into();
            }else{self.toggle_realtime_preview();}
            return;
        }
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
        if self.viewport_layout_for_document(doc)||self.viewport_hardware_for_document(doc){
            self.status="Switch to Final for authored RAM preview · Layout and Fast Preview support live playback".into();
            return;
        }
        // Editor camera previews deliberately bypass the composition cache.
        // Waiting on its fill frontier would hold the playhead indefinitely.
        if self.editor_view().is_some(){
            self.toggle_realtime_preview();
            return;
        }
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
                egui::ScrollArea::horizontal()
                    .id_salt("timeline-toolbar-single-row")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            self.time_field(ui, doc, editor::timeline_frames(doc).unwrap_or(1));
                            ui.separator();
                            if icons::button(
                                ui,
                                icons::Icon::Graph,
                                self.authoring.graph,
                                "Graph Editor",
                            )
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
                                self.ux.prefs.combined_dimensions =
                                    !self.ux.prefs.combined_dimensions;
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
                            self.timeline_zoom_controls(ui, doc);
                            ui.separator();
                            ui.small(format!("{} cached", self.preview_cache.frame_count()))
                                .on_hover_text(
                                    "Preview frames cache automatically · Edit → Purge All Caches",
                                );
                        })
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

#[cfg(test)]
mod viewer_scroll_tests {
    use super::*;
    #[test]
    fn narrow_viewer_scrollbar_does_not_cover_or_block_buttons() {
        let ctx=egui::Context::default();
        let mut button=Rect::NOTHING;
        let mut clip=Rect::NOTHING;
        let mut clicked=false;
        let mut paint=|events:Vec<egui::Event>| {
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(240.,140.))),events,..Default::default()},|root|{
                egui::CentralPanel::default().show(root,|ui|{
                    let chrome=viewer_chrome(ui);
                    let mut cell=chrome_cell(ui,"test-tools",chrome.left,false);
                    inline_viewer_tools(&mut cell,|ui|{
                        assert!(!ui.spacing().scroll.floating);
                        assert_eq!(ui.spacing().scroll.bar_width,3.);
                        let r=ui.add_sized([55.,21.],egui::Button::new("First"));
                        button=r.rect;clip=ui.clip_rect();clicked|=r.clicked();
                        for _ in 0..15 {ui.add_sized([55.,21.],egui::Button::new("More"));}
                    });
                });
            });
            out.textures_delta.clear();
            (button,clip,clicked)
        };
        let (r,_,_)=paint(vec![]);
        let pos=r.center();
        paint(vec![egui::Event::PointerMoved(pos)]);
        let click=|pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        paint(vec![click(true)]);
        let (r,clip,clicked)=paint(vec![click(false)]);
        assert!(clip.contains_rect(r),"the button must remain fully inside its content clip, not covered by the bar: {r:?} {clip:?}");
        assert!(clicked,"hovering the scrollable toolbar must not intercept button input");
    }
}

#[cfg(test)]
mod revised_viewer_transport_tests {
    use super::*;
    #[test]
    fn transport_is_centered_in_entire_viewer_at_narrow_and_wide_widths(){
        for width in [180.,240.,450.,900.] {let available=Rect::from_min_size(egui::pos2(37.,14.),egui::vec2(width,320.));let c=viewer_chrome_rect(available);
            assert_eq!(c.right.center().x,available.center().x);assert_eq!(c.clock.right(),c.right.left());assert_eq!(c.range.left(),c.right.right());
            assert_eq!(c.left.width(),width);assert_eq!(c.content.bottom(),c.right.top());assert_eq!(c.right.bottom(),c.left.top());assert_eq!(c.left.bottom(),c.ruler.top());
        }
        assert_eq!(viewer_timecode(143,24.),"00:00:05:23");assert_eq!(viewer_timecode(1800,29.97),"00:01:00:00");
    }
}
