//! Small reusable egui widgets (cards, key/value rows, metrics).

use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, Pos2, RichText, Stroke};
use std::f32::consts::PI;
use std::time::Duration;

/// Draws a power symbol (an open ring with a bar). Painted rather than taken from a font,
/// because the ⏻ glyph is missing from egui's built-in fonts on some systems.
pub(super) fn paint_power_icon(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(radius * 0.22, color);
    // The ring is open at the top: from 60° right of "up" round to 60° left of it.
    let ring: Vec<Pos2> = (0..=24)
        .map(|step| {
            #[allow(clippy::cast_precision_loss, reason = "step <= 24")]
            let angle = -PI / 2.0 + PI / 3.0 + (step as f32) * (5.0 * PI / 3.0) / 24.0;
            center + radius * egui::vec2(angle.cos(), angle.sin())
        })
        .collect();
    painter.add(egui::Shape::line(ring, stroke));
    painter.line_segment(
        [
            center - egui::vec2(0.0, radius * 1.1),
            center - egui::vec2(0.0, radius * 0.15),
        ],
        stroke,
    );
}

/// A compact human duration: "45 s", "6 min 49 s", "2 h 5 min".
pub(super) fn human_duration(duration: Duration) -> String {
    let secs = duration.as_secs();
    match (secs / 3600, secs / 60 % 60, secs % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s} s"),
        (h, m, _) => format!("{h} h {m} min"),
    }
}

pub(super) fn connection_step(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    active: bool,
    state_color: Color32,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(if active { "●" } else { "○" })
                .size(10.0)
                .color(if active {
                    state_color
                } else {
                    ui.visuals().weak_text_color()
                }),
        );
        ui.vertical(|ui| {
            ui.label(RichText::new(label).size(10.0).strong());
            ui.label(RichText::new(value).size(9.5).weak());
        });
    });
    ui.add_space(5.0);
}

pub(super) fn card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::NONE
        .fill(ui.visuals().faint_bg_color)
        .stroke(Stroke::new(1.0, ui.visuals().window_stroke().color))
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::same(15))
        .show(ui, |ui| {
            let available_width = ui.available_width();
            ui.set_width(available_width);
            ui.label(RichText::new(title).size(14.0).strong());
            ui.add_space(9.0);
            add_contents(ui);
        });
}

pub(super) fn key_value(ui: &mut egui::Ui, key: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(key)
                .color(ui.visuals().weak_text_color())
                .strong(),
        );
        ui.add_space(14.0);
        ui.label(value);
    });
    ui.add_space(4.0);
}

pub(super) fn status_metric(ui: &mut egui::Ui, label: &str, value: &str, value_color: Color32) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).size(9.5).weak());
        ui.add_space(1.0);
        ui.label(RichText::new(value).size(12.0).strong().color(value_color));
    });
}

#[cfg(test)]
mod tests {
    use super::human_duration;
    use std::time::Duration;

    #[test]
    fn durations_read_naturally() {
        assert_eq!(human_duration(Duration::from_secs(45)), "45 s");
        assert_eq!(human_duration(Duration::from_secs(409)), "6 min 49 s");
        assert_eq!(
            human_duration(Duration::from_secs(2 * 3600 + 5 * 60 + 9)),
            "2 h 5 min"
        );
    }
}
