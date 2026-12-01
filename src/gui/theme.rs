//! Colour themes: a few presets, each a [`Palette`] that also drives the egui visuals.
//!
//! Every coloured fill comes in a pair with the text drawn on it, so no preset can end up with
//! dark text on a dark button. Draw code asks [`palette`] for colours instead of hard-coding
//! them; the active palette lives in egui's temporary data.

use super::GuiApp;
use eframe::egui::{self, Color32, CornerRadius, Id};

/// A user-selectable theme. `Dark` and `Light` keep their names so saved preferences load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum ThemeMode {
    /// Follows the operating system's light/dark setting.
    System,
    Dark,
    Light,
    Ocean,
    Sand,
    HighContrast,
}

impl ThemeMode {
    pub(super) const ALL: [Self; 6] = [
        Self::System,
        Self::Dark,
        Self::Light,
        Self::Ocean,
        Self::Sand,
        Self::HighContrast,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Ocean => "Ocean",
            Self::Sand => "Sand",
            Self::HighContrast => "High contrast",
        }
    }

    /// The palette to use; `System` resolves through `system_dark`.
    pub(super) fn palette(self, system_dark: bool) -> Palette {
        match self {
            Self::System if system_dark => Palette::DARK,
            Self::Dark => Palette::DARK,
            Self::System | Self::Light => Palette::LIGHT,
            Self::Ocean => Palette::OCEAN,
            Self::Sand => Palette::SAND,
            Self::HighContrast => Palette::HIGH_CONTRAST,
        }
    }

    /// The quick sun/moon toggle: from any dark theme to `Light`, from any light one to `Dark`.
    pub(super) fn toggled(self, system_dark: bool) -> Self {
        if self.palette(system_dark).dark {
            Self::Light
        } else {
            Self::Dark
        }
    }
}

/// The colours of one theme. Pairs: `text` on every `*_fill`/`*_bg`/`badge_*` and on the
/// widget backgrounds; `on_accent` on `accent`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Palette {
    pub(super) dark: bool,
    panel: Color32,
    window: Color32,
    faint: Color32,
    extreme: Color32,
    widget: Color32,
    widget_hovered: Color32,
    widget_active: Color32,
    pub(super) text: Color32,
    pub(super) strong: Color32,
    pub(super) weak: Color32,
    /// Solid accent (primary button, logo), with `on_accent` text.
    pub(super) accent: Color32,
    pub(super) on_accent: Color32,
    /// Tinted accent for secondary buttons and selected items.
    pub(super) accent_fill: Color32,
    pub(super) accent_stroke: Color32,
    hyperlink: Color32,
    pub(super) danger_fill: Color32,
    pub(super) danger_stroke: Color32,
    pub(super) error_bg: Color32,
    pub(super) success: Color32,
    pub(super) warning: Color32,
    pub(super) critical: Color32,
    pub(super) neutral: Color32,
    pub(super) badge_error: Color32,
    pub(super) badge_warn: Color32,
    pub(super) badge_success: Color32,
    pub(super) badge_info: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

impl Palette {
    const DARK: Self = Self {
        dark: true,
        panel: rgb(15, 18, 24),
        window: rgb(17, 21, 28),
        faint: rgb(24, 29, 38),
        extreme: rgb(10, 13, 17),
        widget: rgb(30, 37, 48),
        widget_hovered: rgb(38, 47, 61),
        widget_active: rgb(46, 78, 123),
        text: rgb(221, 226, 235),
        strong: rgb(255, 255, 255),
        weak: rgb(150, 158, 172),
        accent: rgb(45, 100, 185),
        on_accent: rgb(255, 255, 255),
        accent_fill: rgb(34, 54, 82),
        accent_stroke: rgb(67, 109, 163),
        hyperlink: rgb(120, 170, 245),
        danger_fill: rgb(112, 45, 57),
        danger_stroke: rgb(148, 66, 80),
        error_bg: rgb(57, 28, 34),
        success: rgb(60, 205, 125),
        warning: rgb(245, 180, 50),
        critical: rgb(235, 90, 100),
        neutral: rgb(130, 140, 155),
        badge_error: rgb(80, 38, 48),
        badge_warn: rgb(86, 67, 31),
        badge_success: rgb(27, 72, 53),
        badge_info: rgb(30, 60, 91),
    };

    const LIGHT: Self = Self {
        dark: false,
        panel: rgb(244, 247, 251),
        window: rgb(249, 251, 254),
        faint: rgb(235, 239, 245),
        extreme: rgb(255, 255, 255),
        widget: rgb(226, 231, 239),
        widget_hovered: rgb(214, 222, 234),
        widget_active: rgb(196, 212, 236),
        text: rgb(30, 36, 48),
        strong: rgb(0, 0, 0),
        weak: rgb(90, 99, 115),
        accent: rgb(37, 99, 195),
        on_accent: rgb(255, 255, 255),
        accent_fill: rgb(212, 226, 249),
        accent_stroke: rgb(120, 160, 220),
        hyperlink: rgb(30, 85, 170),
        danger_fill: rgb(250, 220, 225),
        danger_stroke: rgb(215, 130, 142),
        error_bg: rgb(253, 236, 238),
        success: rgb(20, 130, 75),
        warning: rgb(165, 105, 0),
        critical: rgb(190, 40, 55),
        neutral: rgb(105, 115, 130),
        badge_error: rgb(250, 215, 220),
        badge_warn: rgb(250, 234, 200),
        badge_success: rgb(210, 240, 222),
        badge_info: rgb(214, 228, 250),
    };

    const OCEAN: Self = Self {
        dark: true,
        panel: rgb(12, 24, 28),
        window: rgb(15, 29, 34),
        faint: rgb(21, 38, 44),
        extreme: rgb(7, 16, 19),
        widget: rgb(26, 46, 53),
        widget_hovered: rgb(33, 58, 66),
        widget_active: rgb(30, 92, 98),
        text: rgb(220, 234, 236),
        strong: rgb(255, 255, 255),
        weak: rgb(140, 166, 171),
        accent: rgb(15, 115, 122),
        on_accent: rgb(255, 255, 255),
        accent_fill: rgb(20, 60, 66),
        accent_stroke: rgb(45, 130, 135),
        hyperlink: rgb(100, 210, 215),
        danger_fill: rgb(110, 42, 52),
        danger_stroke: rgb(150, 70, 80),
        error_bg: rgb(55, 28, 34),
        success: rgb(70, 210, 150),
        warning: rgb(240, 190, 80),
        critical: rgb(240, 100, 105),
        neutral: rgb(125, 148, 152),
        badge_error: rgb(80, 38, 48),
        badge_warn: rgb(84, 68, 30),
        badge_success: rgb(22, 72, 56),
        badge_info: rgb(20, 60, 66),
    };

    const SAND: Self = Self {
        dark: false,
        panel: rgb(248, 244, 236),
        window: rgb(252, 249, 243),
        faint: rgb(240, 234, 222),
        extreme: rgb(255, 253, 248),
        widget: rgb(234, 226, 211),
        widget_hovered: rgb(225, 215, 197),
        widget_active: rgb(212, 197, 170),
        text: rgb(45, 38, 30),
        strong: rgb(0, 0, 0),
        weak: rgb(110, 97, 82),
        accent: rgb(150, 80, 30),
        on_accent: rgb(255, 255, 255),
        accent_fill: rgb(244, 224, 200),
        accent_stroke: rgb(200, 150, 105),
        hyperlink: rgb(140, 70, 20),
        danger_fill: rgb(248, 218, 212),
        danger_stroke: rgb(212, 135, 125),
        error_bg: rgb(252, 234, 230),
        success: rgb(35, 120, 55),
        warning: rgb(150, 95, 0),
        critical: rgb(180, 40, 40),
        neutral: rgb(120, 108, 92),
        badge_error: rgb(248, 213, 208),
        badge_warn: rgb(245, 228, 192),
        badge_success: rgb(214, 236, 212),
        badge_info: rgb(244, 224, 200),
    };

    const HIGH_CONTRAST: Self = Self {
        dark: true,
        panel: rgb(0, 0, 0),
        window: rgb(8, 8, 8),
        faint: rgb(22, 22, 22),
        extreme: rgb(0, 0, 0),
        widget: rgb(34, 34, 34),
        widget_hovered: rgb(54, 54, 54),
        widget_active: rgb(80, 80, 80),
        text: rgb(255, 255, 255),
        strong: rgb(255, 255, 255),
        weak: rgb(205, 205, 205),
        accent: rgb(255, 214, 0),
        on_accent: rgb(0, 0, 0),
        accent_fill: rgb(70, 58, 0),
        accent_stroke: rgb(255, 214, 0),
        hyperlink: rgb(255, 230, 90),
        danger_fill: rgb(110, 0, 0),
        danger_stroke: rgb(255, 100, 100),
        error_bg: rgb(60, 0, 0),
        success: rgb(0, 235, 125),
        warning: rgb(255, 214, 0),
        critical: rgb(255, 110, 110),
        neutral: rgb(190, 190, 190),
        badge_error: rgb(100, 0, 0),
        badge_warn: rgb(90, 70, 0),
        badge_success: rgb(0, 75, 35),
        badge_info: rgb(0, 50, 100),
    };

    fn visuals(&self) -> egui::Visuals {
        let mut v = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.window_corner_radius = CornerRadius::same(12);
        v.panel_fill = self.panel;
        v.window_fill = self.window;
        v.faint_bg_color = self.faint;
        v.extreme_bg_color = self.extreme;
        v.weak_text_color = Some(self.weak);
        v.hyperlink_color = self.hyperlink;
        // Selected labels and text selection use the tint, so the theme's text stays readable.
        v.selection.bg_fill = self.accent_fill;
        v.selection.stroke.color = self.strong;
        let widgets = &mut v.widgets;
        widgets.noninteractive.bg_fill = self.faint;
        widgets.noninteractive.fg_stroke.color = self.text;
        for (state, fill) in [
            (&mut widgets.inactive, self.widget),
            (&mut widgets.hovered, self.widget_hovered),
            (&mut widgets.active, self.widget_active),
            (&mut widgets.open, self.widget_active),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.corner_radius = CornerRadius::same(8);
        }
        widgets.inactive.fg_stroke.color = self.text;
        widgets.hovered.fg_stroke.color = self.strong;
        widgets.active.fg_stroke.color = self.strong;
        widgets.open.fg_stroke.color = self.strong;
        v
    }

    /// Every text/background pair the GUI draws, for the contrast check.
    #[cfg(test)]
    fn text_pairs(&self) -> Vec<(&'static str, Color32, Color32)> {
        let mut pairs = vec![("on_accent/accent", self.on_accent, self.accent)];
        for (name, background) in [
            ("panel", self.panel),
            ("window", self.window),
            ("faint", self.faint),
            ("extreme", self.extreme),
            ("widget", self.widget),
            ("widget_hovered", self.widget_hovered),
            ("widget_active", self.widget_active),
            ("accent_fill", self.accent_fill),
            ("danger_fill", self.danger_fill),
            ("error_bg", self.error_bg),
            ("badge_error", self.badge_error),
            ("badge_warn", self.badge_warn),
            ("badge_success", self.badge_success),
            ("badge_info", self.badge_info),
        ] {
            pairs.push((name, self.text, background));
        }
        pairs
    }
}

/// The active palette (the dark one before the first [`GuiApp::apply_theme`]).
pub(super) fn palette(ctx: &egui::Context) -> Palette {
    ctx.data(|data| data.get_temp(Id::NULL))
        .unwrap_or(Palette::DARK)
}

impl GuiApp {
    pub(super) fn system_dark(ctx: &egui::Context) -> bool {
        ctx.system_theme() != Some(egui::Theme::Light)
    }

    /// Applies the preferred theme; cheap to call every frame (only a change does work), which
    /// keeps `System` in step with the operating system.
    pub(super) fn apply_theme(&self, ctx: &egui::Context) {
        let palette = self.prefs.theme.palette(Self::system_dark(ctx));
        if ctx.data(|data| data.get_temp::<Palette>(Id::NULL)) == Some(palette) {
            return;
        }
        ctx.data_mut(|data| data.insert_temp(Id::NULL, palette));
        ctx.set_visuals(palette.visuals());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2.x relative luminance.
    fn luminance(color: Color32) -> f64 {
        let channel = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_text_is_readable_on_its_background() {
        for mode in ThemeMode::ALL {
            for system_dark in [true, false] {
                let palette = mode.palette(system_dark);
                for (name, text, background) in palette.text_pairs() {
                    let ratio = contrast(text, background);
                    assert!(
                        ratio >= 4.5,
                        "{} {name}: contrast {ratio:.2} < 4.5 (WCAG AA)",
                        mode.label()
                    );
                }
                for (name, color) in [
                    ("weak", palette.weak),
                    ("success", palette.success),
                    ("warning", palette.warning),
                    ("critical", palette.critical),
                ] {
                    let ratio = contrast(color, palette.panel);
                    assert!(
                        ratio >= 3.0,
                        "{} {name} on panel: contrast {ratio:.2} < 3",
                        mode.label()
                    );
                }
            }
        }
    }

    #[test]
    fn the_quick_toggle_switches_between_light_and_dark() {
        assert_eq!(ThemeMode::Ocean.toggled(true), ThemeMode::Light);
        assert_eq!(ThemeMode::Sand.toggled(true), ThemeMode::Dark);
        assert_eq!(ThemeMode::System.toggled(false), ThemeMode::Dark);
        assert_eq!(ThemeMode::System.toggled(true), ThemeMode::Light);
    }
}
