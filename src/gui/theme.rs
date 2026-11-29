//! Colour palette and light/dark egui visuals.

use super::GuiApp;
use eframe::egui::{self, Color32, CornerRadius};

pub(super) const ACCENT: Color32 = Color32::from_rgb(82, 137, 223);
pub(super) const ACCENT_HOVER: Color32 = Color32::from_rgb(96, 151, 238);
pub(super) const ACCENT_MUTED: Color32 = Color32::from_rgb(34, 54, 82);
pub(super) const DANGER: Color32 = Color32::from_rgb(112, 45, 57);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum ThemeMode {
    Dark,
    Light,
}

impl GuiApp {
    pub(super) fn apply_theme(&self, ctx: &egui::Context) {
        match self.prefs.theme {
            ThemeMode::Dark => {
                let mut v = egui::Visuals::dark();
                v.window_corner_radius = CornerRadius::same(12);
                v.panel_fill = Color32::from_rgb(15, 18, 24);
                v.window_fill = Color32::from_rgb(17, 21, 28);
                v.faint_bg_color = Color32::from_rgb(24, 29, 38);
                v.extreme_bg_color = Color32::from_rgb(10, 13, 17);
                v.widgets.noninteractive.bg_fill = Color32::from_rgb(24, 29, 38);
                v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(221, 226, 235);
                v.widgets.inactive.bg_fill = Color32::from_rgb(26, 32, 42);
                v.widgets.hovered.bg_fill = Color32::from_rgb(33, 41, 53);
                v.widgets.active.bg_fill = Color32::from_rgb(46, 78, 123);
                v.widgets.inactive.corner_radius = CornerRadius::same(8);
                v.widgets.hovered.corner_radius = CornerRadius::same(8);
                v.widgets.active.corner_radius = CornerRadius::same(8);
                v.selection.bg_fill = ACCENT;
                v.selection.stroke.color = Color32::WHITE;
                v.hyperlink_color = ACCENT_HOVER;
                ctx.set_visuals(v);
            }
            ThemeMode::Light => {
                let mut v = egui::Visuals::light();
                v.window_corner_radius = CornerRadius::same(12);
                v.panel_fill = Color32::from_rgb(244, 247, 251);
                v.window_fill = Color32::from_rgb(249, 251, 254);
                v.faint_bg_color = Color32::from_rgb(235, 239, 245);
                v.extreme_bg_color = Color32::from_rgb(255, 255, 255);
                v.widgets.inactive.corner_radius = CornerRadius::same(8);
                v.widgets.hovered.corner_radius = CornerRadius::same(8);
                v.widgets.active.corner_radius = CornerRadius::same(8);
                v.selection.bg_fill = ACCENT;
                v.selection.stroke.color = Color32::WHITE;
                v.hyperlink_color = Color32::from_rgb(55, 103, 176);
                ctx.set_visuals(v);
            }
        }
    }
}
