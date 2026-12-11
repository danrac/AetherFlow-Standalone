//! Shared Studio chrome, matched to the CEP Runtime Manager CSS palette.
//! Native macOS menus retain the operating system appearance.
use eframe::egui::{self, Color32, FontId, Stroke, TextStyle};

pub(super) const BACKGROUND: Color32 = Color32::from_rgb(0x17, 0x19, 0x1d);
pub(super) const PANEL: Color32 = Color32::from_rgb(0x23, 0x26, 0x2b);
pub(super) const CARD: Color32 = Color32::from_rgb(0x2b, 0x2f, 0x35);
pub(super) const BORDER: Color32 = Color32::from_rgb(0x3a, 0x40, 0x48);
pub(super) const TEXT: Color32 = Color32::from_rgb(0xed, 0xf0, 0xf4);
pub(super) const MUTED: Color32 = Color32::from_rgb(0xae, 0xb6, 0xc2);
pub(super) const ACCENT: Color32 = Color32::from_rgb(0x69, 0xc7, 0xb6);
pub(super) const ACCENT_STRONG: Color32 = Color32::from_rgb(0x4d, 0xaf, 0x9e);
pub(super) const WARNING: Color32 = Color32::from_rgb(0xf0, 0xb2, 0x5d);

pub(super) fn apply(style: &mut egui::Style) {
    // Keep the editor's dense timeline geometry; menus and dialogs share the
    // reference palette without changing property hit targets or row heights.
    style.spacing.item_spacing = egui::vec2(5., 3.);
    style.spacing.interact_size = egui::vec2(30., 20.);
    style.spacing.button_padding = egui::vec2(5., 2.);
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(12.));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(12.));
    let visuals = &mut style.visuals;
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = PANEL;
    visuals.faint_bg_color = CARD;
    visuals.extreme_bg_color = Color32::from_rgb(0x10, 0x12, 0x15);
    visuals.code_bg_color = BACKGROUND;
    visuals.weak_text_color = Some(MUTED);
    visuals.window_stroke = Stroke::new(1., BORDER);
    visuals.window_corner_radius = 8.into();
    visuals.menu_corner_radius = 6.into();
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = WARNING;
    visuals.selection.bg_fill = Color32::from_rgb(45, 76, 73);
    visuals.selection.stroke = Stroke::new(1., TEXT);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = 4.into();
        widget.bg_stroke = Stroke::new(1., BORDER);
        widget.fg_stroke = Stroke::new(1., TEXT);
    }
    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = PANEL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1., MUTED);
    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(49, 62, 65);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(49, 62, 65);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1., ACCENT_STRONG);
    visuals.widgets.active.bg_fill = Color32::from_rgb(45, 76, 73);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(45, 76, 73);
    visuals.widgets.active.bg_stroke = Stroke::new(1., ACCENT);
    visuals.widgets.open = visuals.widgets.active;
    super::icons::apply_text_edit_focus_visual(style);
}
