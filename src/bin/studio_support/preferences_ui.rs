use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum PreferencePage {
    #[default]
    Guides,
    Appearance,
    Memory,
    Disk,
    Project,
    Keyboard,
    Runtime,
    ExternalAssistants,
}

impl PreferencePage {
    const PAGES: [(Self, &'static str); 8] = [
        (Self::Appearance, "Appearance"),
        (Self::Guides, "Grids & Guides"),
        (Self::Memory, "Memory & Performance"),
        (Self::Disk, "Disk & Cache"),
        (Self::Project, "Project & Recovery"),
        (Self::Keyboard, "Keyboard Commands"),
        (Self::Runtime, "Runtime & Models"),
        (Self::ExternalAssistants, "Model Connection"),
    ];

    fn label(self) -> &'static str {
        Self::PAGES.iter().find(|(p, _)| *p == self).unwrap().1
    }
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct GuideAppearance {
    pub action_width: f32,
    pub action_height: f32,
    pub title_width: f32,
    pub title_height: f32,
    pub safe_color: [u8; 4],
    pub thirds_color: [u8; 3],
    pub thirds_opacity: u8,
    pub thirds_width: f32,
}

impl Default for GuideAppearance {
    fn default() -> Self {
        Self {
            action_width: 90.,
            action_height: 90.,
            title_width: 80.,
            title_height: 80.,
            safe_color: [230, 230, 230, 150],
            thirds_color: [230; 3],
            thirds_opacity: 150,
            thirds_width: 1.,
        }
    }
}

impl GuideAppearance {
    pub fn safe_rects(&self, canvas: Rect) -> [Rect; 2] {
        let fit = |width: f32, height: f32| {
            Rect::from_center_size(
                canvas.center(),
                canvas.size() * egui::vec2(width, height) / 100.,
            )
        };
        let w = self.action_width.clamp(10., 100.);
        let h = self.action_height.clamp(10., 100.);
        [
            fit(w, h),
            fit(
                self.title_width.clamp(10., w),
                self.title_height.clamp(10., h),
            ),
        ]
    }

    pub fn safe_stroke(&self) -> egui::Stroke {
        let [r, g, b, a] = self.safe_color;
        egui::Stroke::new(1., Color32::from_rgba_unmultiplied(r, g, b, a))
    }

    pub fn thirds_stroke(&self) -> egui::Stroke {
        let [r, g, b] = self.thirds_color;
        egui::Stroke::new(
            self.thirds_width.clamp(0.5, 5.),
            Color32::from_rgba_unmultiplied(r, g, b, self.thirds_opacity),
        )
    }
}

impl Studio {
    pub(in crate) fn open_external_assistant_settings(&mut self) {
        self.ux.preference_page = PreferencePage::ExternalAssistants;
        self.ux.preferences_open = true;
    }

    pub(crate) fn apply_interface_appearance(&mut self, ctx: &egui::Context) {
        ctx.set_zoom_factor(self.ux.prefs.ui_scale.clamp(0.8, 1.5));
        let seed = self
            .ux
            .appearance_seed
            .get_or_insert_with(|| ctx.global_style().visuals.clone());
        let factor = self.ux.prefs.ui_brightness.clamp(0.65, 1.5);
        let adjust = |color: Color32| {
            let [r, g, b, a] = color.to_srgba_unmultiplied();
            let rgb = [r, g, b].map(|v| (v as f32 * factor).round().clamp(0., 255.) as u8);
            Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a)
        };
        let mut visuals = seed.clone();
        if factor != 1. {
            visuals.panel_fill = adjust(visuals.panel_fill);
            visuals.window_fill = adjust(visuals.window_fill);
            visuals.faint_bg_color = adjust(visuals.faint_bg_color);
            visuals.extreme_bg_color = adjust(visuals.extreme_bg_color);
            for widget in [
                &mut visuals.widgets.noninteractive,
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
                &mut visuals.widgets.open,
            ] {
                widget.bg_fill = adjust(widget.bg_fill);
                widget.weak_bg_fill = adjust(widget.weak_bg_fill);
            }
        }
        ctx.set_visuals(visuals);
    }

    pub(super) fn preferences_window(&mut self, ctx: &egui::Context) {
        if !self.ux.preferences_open {
            self.ux.scratch_space = None;
            self.ux.preference_draft = None;
            return;
        }
        if self.ux.preference_draft.is_none() {
            self.ux.preference_draft = serde_json::to_value(&self.ux.prefs)
                .ok().and_then(|v|serde_json::from_value(v).ok());
            self.ux.preference_error.clear();
            self.begin_connection_preferences();
        }
        let screen=ctx.content_rect();
        let width=(screen.width()-32.).clamp(260.,920.);
        let height=(screen.height()-32.).clamp(220.,660.);
        let mut cancel=false;
        let mut save=false;
        egui::Modal::new(egui::Id::new("aetherflow-preferences-modal")).show(ctx,|ui|{
            ui.set_min_size(egui::vec2(width,height));
            ui.set_max_size(egui::vec2(width,height));
            ui.heading("Preferences");
            ui.add_space(8.);
            ui.separator();
            let body_height=(height-110.).max(100.);
            ui.horizontal_top(|ui|{
                let side=(width*0.29).clamp(112.,220.);
                ui.allocate_ui_with_layout(egui::vec2(side,body_height),egui::Layout::top_down(egui::Align::Min),|ui|{
                    egui::ScrollArea::vertical().id_salt("preferences-categories").max_height(body_height).show(ui,|ui|{
                        for (page,title) in PreferencePage::PAGES{
                            ui.selectable_value(&mut self.ux.preference_page,page,title);
                        }
                    });
                });
                ui.separator();
                let right=ui.available_width().max(100.);
                ui.allocate_ui_with_layout(egui::vec2(right,body_height),egui::Layout::top_down(egui::Align::Min),|ui|{
                    ui.heading(self.ux.preference_page.label());
                    ui.add_space(8.);
                    egui::ScrollArea::vertical().id_salt(self.ux.preference_page.label())
                        .max_height((body_height-40.).max(60.)).show(ui,|ui|{
                            // The editable application settings never become active merely
                            // by drawing the dialog. Live actions remain explicit buttons.
                            if let Some(draft)=self.ux.preference_draft.take(){
                                let active=std::mem::replace(&mut self.ux.prefs,draft);
                                self.ux.preference_drawing_draft=true;
                                self.preferences_page(ui,ctx);
                                self.ux.preference_drawing_draft=false;
                                self.ux.preference_draft=Some(std::mem::replace(&mut self.ux.prefs,active));
                            }
                        });
                });
            });
            ui.separator();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                save=ui.button("Save").clicked();
                cancel=ui.button("Cancel").clicked();
                if !self.ux.preference_error.is_empty(){ui.label(&self.ux.preference_error);}
            });
        });
        if cancel {
            self.ux.preference_draft=None;
            self.cancel_connection_preferences();
            self.ux.preferences_open=false;
            self.ux.scratch_space=None;
        } else if save {
            if let Some(draft)=self.ux.preference_draft.take(){
                let active=std::mem::replace(&mut self.ux.prefs,draft);
                self.save_preferences_from_window();
                if self.ux.preference_error=="Preferences and workspace saved"{
                    // Apply only after the real atomic preference write succeeds.
                    let resident=self.ux.prefs.resident_scene_stage_preview;
                    self.ux.prefs.resident_scene_stage_preview=active.resident_scene_stage_preview;
                    self.set_resident_scene_stage_preview(resident);
                    self.preview_cache.set_budget(self.ux.prefs.preview_cache_mib);
                    aetherflow_headless::media_scratch::configure(self.ux.prefs.scratch_disk.clone());
                    self.apply_interface_appearance(ctx);
                    self.finish_connection_preferences();
                    self.ux.preferences_open=false;
                }else{
                    self.ux.preference_draft=Some(std::mem::replace(&mut self.ux.prefs,active));
                }
            }
        }
    }

    fn preferences_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        match self.ux.preference_page {
            PreferencePage::Guides => {
                ui.label("Safe areas are percentages of the frame. Guides never export.");
                let style = &mut self.ux.prefs.guide_appearance;
                ui.add(
                    egui::Slider::new(&mut style.action_width, 10. ..=100.)
                        .text("Action-safe width")
                        .suffix("%"),
                );
                ui.add(
                    egui::Slider::new(&mut style.action_height, 10. ..=100.)
                        .text("Action-safe height")
                        .suffix("%"),
                );
                ui.add(
                    egui::Slider::new(&mut style.title_width, 10. ..=style.action_width.max(10.))
                        .text("Title-safe width")
                        .suffix("%"),
                );
                ui.add(
                    egui::Slider::new(&mut style.title_height, 10. ..=style.action_height.max(10.))
                        .text("Title-safe height")
                        .suffix("%"),
                );
                style.title_width = style.title_width.min(style.action_width);
                style.title_height = style.title_height.min(style.action_height);
                ui.horizontal(|ui| {
                    ui.label("Safe guide color");
                    ui.color_edit_button_srgba_unmultiplied(&mut style.safe_color);
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Thirds color");
                    ui.color_edit_button_srgb(&mut style.thirds_color);
                });
                let mut opacity = f32::from(style.thirds_opacity) * 100. / 255.;
                if ui
                    .add(
                        egui::Slider::new(&mut opacity, 0. ..=100.)
                            .text("Thirds opacity")
                            .suffix("%")
                            .fixed_decimals(0),
                    )
                    .changed()
                {
                    style.thirds_opacity = (opacity * 255. / 100.).round() as u8;
                }
                ui.add(
                    egui::Slider::new(&mut style.thirds_width, 0.5..=5.)
                        .text("Thirds line width")
                        .suffix(" pt")
                        .step_by(0.25),
                );
                if ui.button("Reset guide defaults").clicked() {
                    *style = GuideAppearance::default();
                }
            }
            PreferencePage::Appearance => {
                let mut scale = self.ux.prefs.ui_scale * 100.;
                let mut brightness = self.ux.prefs.ui_brightness * 100.;
                let s = ui
                    .add(
                        egui::Slider::new(&mut scale, 80. ..=150.)
                            .text("Interface scale")
                            .suffix("%")
                            .step_by(1.),
                    )
                    .changed();
                let b = ui
                    .add(
                        egui::Slider::new(&mut brightness, 65. ..=150.)
                            .text("Interface brightness")
                            .suffix("%")
                            .step_by(1.),
                    )
                    .changed();
                if s || b {
                    self.ux.prefs.ui_scale = scale / 100.;
                    self.ux.prefs.ui_brightness = brightness / 100.;
                    if !self.ux.preference_drawing_draft {self.apply_interface_appearance(ctx);}
                }
                ui.weak("Brightness changes Studio controls, not the artwork.");
                ui.checkbox(
                    &mut self.ux.prefs.space_hand,
                    "Hold Space and drag over a viewer to pan (tap Space to play)",
                );
                ui.separator();
                self.font_library_controls(ui);
            }
            PreferencePage::Memory => {
                let budget = self.ux.prefs.preview_cache_mib.clamp(256, 8192);
                if ui
                    .add(
                        egui::Slider::new(&mut self.ux.prefs.preview_cache_mib, 256..=8192)
                            .text("Preview cache budget")
                            .suffix(" MiB"),
                    )
                    .changed()
                {
                    if !self.ux.preference_drawing_draft {self.preview_cache.set_budget(self.ux.prefs.preview_cache_mib);}
                }
                let used = self.preview_cache.bytes as f64 / (1024. * 1024.);
                ui.label(format!(
                    "Preview cache: {used:.0} / {budget} MiB · {} authored / {} adaptive frames",
                    self.preview_cache.frame_count(),self.preview_cache.adaptive_frame_count()
                ));
                ui.weak("This limits cached preview frames, not all memory used by AetherFlow or local models.");
                let mut resident=self.ux.prefs.resident_scene_stage_preview;
                if ui.checkbox(&mut resident,"Reuse unchanged 3D stage (experimental)").changed(){
                    if self.ux.preference_drawing_draft {self.ux.prefs.resident_scene_stage_preview=resident;} else {self.set_resident_scene_stage_preview(resident);}
                }
                ui.weak("Parked Full Shaded composition previews only. Certified static native 3D can reuse exact pixels during simple 2D solid or supported top Adjustment Layer controls. Other scenes and 3D changes render normally. Up to 96 MiB additional bounded caches.");

                if ui.button("Clear preview and source caches").clicked() {
                    self.dispatch("purge_cache", ctx);
                }
                if ui.button("Scratch Disk Location…").clicked() {
                    self.ux.preference_page = PreferencePage::Disk;
                }
            }
            PreferencePage::Disk => {
                self.scratch_preferences(ui);
            }
            PreferencePage::Project => {
                ui.checkbox(
                    &mut self.ux.prefs.embed_project_path,
                    "Link renders to their saved project (XML metadata)",
                ).on_hover_text("Includes the saved project's absolute local path in exported files. Turn off before sharing renders that should not disclose it.");
                ui.checkbox(
                    &mut self.ux.prefs.automatic_recovery,
                    "Save recovery checkpoints every 30 seconds",
                )
                .on_hover_text(
                    "Recovery keeps media references; it does not duplicate media files.",
                );
            }
            PreferencePage::Keyboard => {
                self.keyboard_preferences(ui);
            }
            PreferencePage::Runtime => self.runtime_manager(ui, ctx),
            PreferencePage::ExternalAssistants => self.external_mcp_settings(ui),
        }
    }

    fn scratch_preferences(&mut self, ui: &mut egui::Ui) {
        ui.strong("Scratch Disk Location");
        let mut folder = self.ux.prefs.scratch_disk.clone();
        ui.label(folder.as_deref().map_or_else(
            || "System temporary folder".into(),
            |p| p.display().to_string(),
        ));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Choose Folder…").clicked() {
                let mut picker =
                    rfd::FileDialog::new().set_title("Choose AetherFlow Scratch Disk Folder");
                if let Some(current) = &folder {
                    picker = picker.set_directory(current);
                }
                if let Some(selected) = picker.pick_folder() {
                    match aetherflow_headless::media_scratch::validate(&selected) {
                        Ok(free) => {
                            self.ux.scratch_space = Some(Ok(free));
                            folder = Some(selected);
                        }
                        Err(e) => self.ux.preference_error = e.message,
                    }
                }
            }
            if ui
                .add_enabled(folder.is_some(), egui::Button::new("Use System Folder"))
                .clicked()
            {
                folder = None;
                self.ux.scratch_space = None;
            }
            if ui.button("Refresh Space").clicked() {
                self.ux.scratch_space = None;
            }
        });
        if folder != self.ux.prefs.scratch_disk {
            self.ux.prefs.scratch_disk = folder.clone();
            if !self.ux.preference_drawing_draft {aetherflow_headless::media_scratch::configure(folder.clone());}
            self.ux.preference_error = "Save to use this scratch folder.".into();
        }
        let status_dir = folder.unwrap_or_else(std::env::temp_dir);
        let space = self.ux.scratch_space.get_or_insert_with(|| {
            aetherflow_headless::media_scratch::free_bytes(&status_dir).map_err(|e| e.message)
        });
        match space {
            Ok(free) => {
                ui.label(format!(
                    "{:.1} GiB free",
                    *free as f64 / (1024. * 1024. * 1024.)
                ));
            }
            Err(message) => {
                ui.colored_label(Color32::LIGHT_RED, message.as_str());
            }
        }
        ui.weak("New native and FFmpeg video staging files only. Source media, projects, models, and final exports stay where they are.");
        ui.weak("A custom disk keeps at least 1 GiB free and never falls back to the system disk.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_keep_true_thirds_and_nested_safe_bounds() {
        let canvas = Rect::from_min_size(egui::pos2(20., 30.), egui::vec2(400., 200.));
        let defaults = GuideAppearance::default();
        let [action, title] = defaults.safe_rects(canvas);
        assert_eq!(action.size(), egui::vec2(360., 180.));
        assert_eq!(title.size(), egui::vec2(320., 160.));
        let custom = GuideAppearance {
            action_width: 70.,
            action_height: 90.,
            title_width: 95.,
            title_height: 50.,
            thirds_width: 3.,
            ..defaults
        };
        let [action, title] = custom.safe_rects(canvas);
        assert_eq!(action.size(), egui::vec2(280., 180.));
        assert_eq!(title.size(), egui::vec2(280., 100.));
        assert_eq!(title.center(), canvas.center());
        assert_eq!(custom.thirds_stroke().width, 3.);
    }

    #[test]
    fn resident_3d_stage_preference_native_checkbox_roundtrips_without_project_edit(){
        let(tx,_)=mpsc::sync_channel(2);let(_,rx)=mpsc::sync_channel(2);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());s.ux.prefs=Preferences::default();s.ux.preference_page=PreferencePage::Memory;
        let ctx=egui::Context::default();let before=s.session.snapshot();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(960.,700.))),events,..Default::default()},|ui|s.preferences_page(ui,&ctx));
        let label=|o:&egui::FullOutput|o.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()=="Reuse unchanged 3D stage (experimental)"=>Some(t.pos+t.galley.size()*0.5),_=>None});
        assert!(!s.ux.prefs.resident_scene_stage_preview);
        let _=draw(&mut s,vec![]);let at=label(&draw(&mut s,vec![])).expect("actual Memory & Performance checkbox");
        let pointer=|pressed|egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        let _=draw(&mut s,vec![egui::Event::PointerMoved(at),pointer(true)]);let _=draw(&mut s,vec![pointer(false)]);
        assert!(s.ux.prefs.resident_scene_stage_preview);assert_eq!(s.session.document(),&before.document);assert_eq!(s.session.revision(),before.revision);
        let restored:Preferences=serde_json::from_slice(&serde_json::to_vec(&s.ux.prefs).unwrap()).unwrap();assert!(restored.resident_scene_stage_preview);
        let _=draw(&mut s,vec![egui::Event::PointerMoved(at),pointer(true)]);let _=draw(&mut s,vec![pointer(false)]);
        assert!(!s.ux.prefs.resident_scene_stage_preview);assert_eq!(s.session.document(),&before.document);
    }

    #[test]
    fn external_assistant_settings_authorize_and_revoke_actual_pointer(){
        if cfg!(windows){return;}
        let(tx,_)=mpsc::sync_channel(2);let(_,rx)=mpsc::sync_channel(2);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.open_external_assistant_settings();
        let ctx=egui::Context::default();let before=s.session.snapshot();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,1800.))),events,..Default::default()},|ui|s.preferences_page(ui,&ctx));
        let label=|o:&egui::FullOutput,caption:&str|o.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()==caption=>Some(t.pos+t.galley.size()*0.5),_=>None});
        let _=draw(&mut s,vec![]);
        let click=|s:&mut Studio,caption:&str|{
            let at=label(&draw(s,vec![]),caption).unwrap_or_else(||panic!("missing {caption}"));
            let event=|pressed|egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
            let _=draw(s,vec![egui::Event::PointerMoved(at),event(true)]);let _=draw(s,vec![event(false)]);
        };
        assert!(label(&draw(&mut s,vec![]),"Allow edits to this composition and its layers").is_none());
        click(&mut s,"Advanced");
        click(&mut s,"Allow edits to this composition and its layers");
        click(&mut s,"Connect model");
        let endpoint=s.capability_tools.external.as_ref().unwrap().path().to_path_buf();
        assert!(endpoint.exists());assert!(!s.capability_tools.open,"settings authorization must not open floating console");
        assert_eq!(s.session.document(),&before.document);assert_eq!(s.session.revision(),before.revision);
        s.ux.preferences_open=false;
        s.preferences_window(&ctx);
        assert!(endpoint.exists());
        s.open_external_assistant_settings();
        click(&mut s,"Revoke authorization");
        assert!(!endpoint.exists());assert!(s.capability_tools.external.is_none());
        assert_eq!(s.session.document(),&before.document);assert_eq!(s.session.revision(),before.revision);
        std::fs::remove_dir_all(endpoint.parent().unwrap()).unwrap();
    }

    #[test]
    fn modal_preferences_cancel_discards_edits_without_mutating_project(){
        let(tx,_)=mpsc::sync_channel(2);let(_,rx)=mpsc::sync_channel(2);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.ux.prefs=Preferences::default();
        s.ux.preferences_open=true;s.ux.preference_page=PreferencePage::Project;
        let ctx=egui::Context::default();let before=s.session.snapshot();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1150.,800.))),events,..Default::default()},|_|s.preferences_window(&ctx));
        let label=|o:&egui::FullOutput,caption:&str|o.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()==caption=>Some(t.pos+t.galley.size()*0.5),_=>None});
        let click=|s:&mut Studio,caption:&str|{
            let _=draw(s,vec![]);let at=label(&draw(s,vec![]),caption).unwrap_or_else(||panic!("missing {caption}"));
            for pressed in [true,false]{let _=draw(s,vec![egui::Event::PointerMoved(at),egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);}
        };
        let active=s.ux.prefs.automatic_recovery;
        click(&mut s,"Save recovery checkpoints every 30 seconds");
        assert_eq!(s.ux.prefs.automatic_recovery,active);
        assert_eq!(s.ux.preference_draft.as_ref().unwrap().automatic_recovery,!active);
        click(&mut s,"Cancel");
        assert!(!s.ux.preferences_open&&s.ux.preference_draft.is_none());
        assert_eq!(s.ux.prefs.automatic_recovery,active);
        assert_eq!(s.session.document(),&before.document);
        assert_eq!(s.session.revision(),before.revision);
        s.open_external_assistant_settings();
        let _=draw(&mut s,vec![]);
        assert_eq!(s.ux.preference_page,PreferencePage::ExternalAssistants);
        click(&mut s,"Allow these project permissions");
        assert!(s.capability_tools.external.is_none());
        click(&mut s,"Cancel");
        assert!(s.capability_tools.external.is_none());
    }

    #[test]
    fn model_connection_one_category_advanced_provider_actual_pointer(){
        let(tx,_)=mpsc::sync_channel(2);let(_,rx)=mpsc::sync_channel(2);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.open_external_assistant_settings();
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1500.,900.))),events,..Default::default()},|_|s.preferences_window(&ctx));
        let label=|o:&egui::FullOutput,caption:&str|o.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(t) if t.galley.text()==caption&&shape.clip_rect.intersects(Rect::from_min_size(t.pos,t.galley.size()))=>Some(t.pos+t.galley.size()*0.5),_=>None});
        let _=draw(&mut s,vec![]);let first=draw(&mut s,vec![]);
        assert!(label(&first,"Connect model").is_some());
        assert!(label(&first,"Allow these project permissions").is_some());
        assert!(label(&first,"Local Models").is_none());
        assert!(label(&first,"Built-in local model").is_none());
        assert!(label(&first,"Copy standard connection settings").is_none());assert!(label(&first,"Auto-connect this project on launch").is_none());assert!(label(&first,"Check local models").is_none());
        let at=label(&first,"Advanced").expect("actual advanced settings expander");
        for pressed in [true,false]{
            let _=draw(&mut s,vec![egui::Event::PointerMoved(at),egui::Event::PointerButton{pos:at,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);
        }
        for _ in 0..3{let _=draw(&mut s,vec![]);}
        let next=draw(&mut s,vec![]);
        assert!(label(&next,"Chat uses").is_some());
        assert!(s.capability_tools.external.is_none());
    }

    #[test]
    fn preferences_pages_render_and_existing_preferences_migrate() {
        let legacy: Preferences =
            serde_json::from_str(r#"{"ui_scale":1.2,"preview_cache_mib":512}"#).unwrap();
        assert_eq!(legacy.ui_scale, 1.2);
        assert_eq!(legacy.ui_brightness, 1.);
        assert_eq!(legacy.preview_cache_mib, 512);
        assert!(!legacy.resident_scene_stage_preview);
        assert!(legacy.scratch_disk.is_none());
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.ux.prefs = legacy;
        s.ux.preferences_open = true;
        let ctx = egui::Context::default();
        for (page, expected) in [
            (PreferencePage::Guides, "Thirds line width"),
            (PreferencePage::Appearance, "Interface brightness"),
            (PreferencePage::Memory, "Preview cache budget"),
            (PreferencePage::Disk, "Scratch Disk Location"),
            (PreferencePage::Project, "Save recovery checkpoints"),
            (PreferencePage::Keyboard, "Find command"),
        ] {
            s.ux.preference_page = page;
            let mut labels = Vec::new();
            for _ in 0..2 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1150., 770.),
                        )),
                        ..Default::default()
                    },
                    |_| s.preferences_window(&ctx),
                );
                output.textures_delta.clear();
                labels.extend(
                    output
                        .shapes
                        .into_iter()
                        .filter_map(|shape| match shape.shape {
                            egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                            _ => None,
                        }),
                );
            }
            assert!(
                labels.iter().any(|label| label.contains(expected)),
                "missing {expected}: {labels:?}"
            );
        }
        s.ux.prefs.guide_appearance.thirds_width = 2.;
        s.ux.prefs.guide_appearance.title_width = 73.;
        s.ux.prefs.scratch_disk = Some(PathBuf::from("/scratch/storage"));
        let bytes = serde_json::to_vec(&s.ux.prefs).unwrap();
        let restored: Preferences = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(restored.guide_appearance.thirds_stroke().width, 2.);
        assert_eq!(restored.guide_appearance.title_width, 73.);
        assert_eq!(restored.scratch_disk, s.ux.prefs.scratch_disk);
        assert_eq!(restored.keys, s.ux.prefs.keys);
    }
}
