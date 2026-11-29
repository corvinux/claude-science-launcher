//! Plan usage card on the Overview tab.

use super::GuiApp;
use super::session::UsageSnapshot;
use super::widgets::card;
use crate::usage::Limit;
use chrono::{DateTime, Local};
use eframe::egui::{self, Align, Color32, Layout, RichText};
use std::time::Duration;

const WARNING: Color32 = Color32::from_rgb(230, 170, 60);
const CRITICAL: Color32 = Color32::from_rgb(225, 85, 95);

impl GuiApp {
    /// Draws the usage card; nothing while usage is unknown or unavailable.
    pub(super) fn usage_card(&mut self, ui: &mut egui::Ui) {
        let Some(snapshot) = self.session.usage.clone() else {
            return;
        };
        ui.add_space(11.0);
        card(ui, "Plan usage", |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Updated {}", ago(snapshot.received.elapsed())))
                        .small()
                        .weak(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .small_button("↻ Refresh")
                        .on_hover_text("Read plan usage from Claude Science now")
                        .clicked()
                    {
                        self.session.request_usage();
                    }
                });
            });
            ui.add_space(6.0);
            draw_limits(ui, &snapshot);
        });
    }
}

fn draw_limits(ui: &mut egui::Ui, snapshot: &UsageSnapshot) {
    if snapshot.usage.limits.is_empty() {
        ui.label(RichText::new("Claude Science reported no plan limits.").weak());
    }
    for limit in &snapshot.usage.limits {
        ui.horizontal(|ui| {
            ui.label(RichText::new(limit.label()).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(format!("{:.0} %", limit.percent)).strong());
            });
        });
        let fraction = (limit.percent / 100.0).clamp(0.0, 1.0);
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a fraction in 0..=1 fits f32"
        )]
        let bar = egui::ProgressBar::new(fraction as f32).fill(severity_color(ui, limit));
        ui.add(bar.desired_height(8.0));
        if let Some(resets) = resets_text(limit) {
            ui.label(RichText::new(resets).small().weak());
        }
        ui.add_space(7.0);
    }
    if let Some(spend) = &snapshot.usage.spend {
        let state = if spend.enabled { "on" } else { "off" };
        let limit = spend
            .limit
            .as_ref()
            .map(|limit| format!(" of {limit}"))
            .unwrap_or_default();
        ui.label(
            RichText::new(format!(
                "Extra usage: {}{limit} · usage credits {state}",
                spend.used
            ))
            .small()
            .weak(),
        );
    }
}

fn severity_color(ui: &egui::Ui, limit: &Limit) -> Color32 {
    match limit.severity.as_str() {
        "normal" | "" if limit.percent < 80.0 => ui.visuals().selection.bg_fill,
        "critical" | "error" | "exceeded" => CRITICAL,
        _ if limit.percent >= 95.0 => CRITICAL,
        _ => WARNING,
    }
}

fn resets_text(limit: &Limit) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(limit.resets_at.as_deref()?).ok()?;
    let local = at.with_timezone(&Local);
    let left = (at.to_utc() - chrono::Utc::now())
        .to_std()
        .unwrap_or_default();
    Some(format!(
        "Resets in {} · {}",
        span(left),
        local.format("%a %d.%m. %H:%M")
    ))
}

/// "2 d 3 h", "1 h 20 min", "5 min".
fn span(duration: Duration) -> String {
    let minutes = duration.as_secs() / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes} min"),
        _ => format!("{days} d {hours} h"),
    }
}

fn ago(elapsed: Duration) -> String {
    match elapsed.as_secs() {
        0..60 => "just now".to_owned(),
        secs => format!("{} ago", span(Duration::from_secs(secs))),
    }
}

#[cfg(test)]
mod tests {
    use super::{ago, span};
    use std::time::Duration;

    #[test]
    fn spans_are_compact() {
        assert_eq!(span(Duration::from_secs(5 * 60 + 59)), "5 min");
        assert_eq!(span(Duration::from_mins(80)), "1 h 20 min");
        assert_eq!(span(Duration::from_mins((2 * 24 + 3) * 60 + 2)), "2 d 3 h");
        assert_eq!(ago(Duration::from_secs(10)), "just now");
        assert_eq!(ago(Duration::from_secs(600)), "10 min ago");
    }
}
