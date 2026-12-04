//! Settings dialog: a centred modal, closed with ✕, Esc or a click outside it.
//!
//! GUI preferences are stored by eframe (see `preferences.rs`); connection settings live in
//! `config.toml`, which can be opened and reloaded from here.

use super::theme::{ThemeMode, palette};
use super::{GuiApp, VERSION};
use crate::config::BrowserMode;
use crate::desktop;
use eframe::egui::{self, Align, CornerRadius, Frame, Layout, Margin, RichText};

const WIDTH: f32 = 480.0;

impl GuiApp {
    pub(super) fn settings_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let frame = Frame::popup(&ctx.global_style())
            .corner_radius(CornerRadius::same(11))
            .inner_margin(Margin::same(18));
        let response = egui::Modal::new(egui::Id::unique("settings-dialog"))
            .frame(frame)
            .show(ctx, |ui| {
                // Narrower than WIDTH on a phone: the frame's margins and some air must fit.
                ui.set_width(WIDTH.min(ctx.content_rect().width() - 60.0));
                let mut close = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Settings").size(16.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui
                            .add(egui::Button::new("✕").frame(false))
                            .on_hover_text("Close (Esc)")
                            .clicked();
                    });
                });
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(ctx.content_rect().height() * 0.7)
                    .show(ui, |ui| {
                        self.appearance_section(ui, ctx);
                        self.startup_section(ui);
                        self.window_section(ui);
                        self.browser_section(ui);
                        self.notifications_section(ui);
                        self.configuration_section(ui);
                        self.about_section(ui);
                    });
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new("Close").fill(palette(ui.ctx()).accent_fill))
                        .clicked()
                    {
                        close = true;
                    }
                });
                close
            });
        if response.inner || response.should_close() {
            self.show_settings = false;
        }
    }

    fn appearance_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section(ui, "Appearance");
        ui.horizontal_wrapped(|ui| {
            ui.label("Theme");
            for mode in ThemeMode::ALL {
                if ui
                    .selectable_label(self.prefs.theme == mode, mode.label())
                    .clicked()
                {
                    self.prefs.theme = mode;
                    self.apply_theme(ctx);
                }
            }
        });
    }

    fn startup_section(&mut self, ui: &mut egui::Ui) {
        section(ui, "Startup");
        ui.checkbox(
            &mut self.prefs.connect_on_start,
            "Connect automatically when the launcher starts",
        );
        let has_tray = self.tray.is_some();
        ui.add_enabled(
            has_tray,
            egui::Checkbox::new(
                &mut self.prefs.start_in_tray,
                "Start hidden in the system tray",
            ),
        )
        .on_disabled_hover_text("No system tray is available on this desktop.");

        let mut autostart = desktop::autostart_enabled();
        let installed = desktop::launcher_command().is_some();
        let response = ui
            .add_enabled(
                installed || autostart,
                egui::Checkbox::new(&mut autostart, "Start the launcher when I log in"),
            )
            .on_disabled_hover_text(
                "Install the launcher (for example as a Nix package) to start it at login.",
            );
        if response.changed() {
            match desktop::set_autostart(autostart) {
                Ok(()) => self.session.log(if autostart {
                    "The launcher will start at login"
                } else {
                    "The launcher will no longer start at login"
                }),
                Err(err) => self
                    .session
                    .log(format!("Could not change start at login: {err:#}")),
            }
        }
    }

    fn window_section(&mut self, ui: &mut egui::Ui) {
        section(ui, "Closing the window");
        let has_tray = self.tray.is_some();
        // Without a tray, closing always quits; show that rather than the stored choice.
        let mut close_to_tray = self.prefs.close_to_tray && has_tray;
        ui.add_enabled_ui(has_tray, |ui| {
            ui.radio_value(
                &mut close_to_tray,
                true,
                "Hide to the system tray (the connection stays up)",
            );
            ui.radio_value(&mut close_to_tray, false, "Quit the launcher (disconnects)");
        })
        .response
        .on_disabled_hover_text("No system tray is available on this desktop, so closing quits.");
        if has_tray {
            self.prefs.close_to_tray = close_to_tray;
        }
    }

    fn browser_section(&mut self, ui: &mut egui::Ui) {
        section(ui, "Browser");
        let from_file = match self.config.browser.mode {
            BrowserMode::Managed => "As in config.toml (managed)",
            BrowserMode::Default => "As in config.toml (default browser)",
        };
        let options = [
            (None, from_file),
            (
                Some(BrowserMode::Managed),
                "Managed · own window and profile, closed on disconnect",
            ),
            (
                Some(BrowserMode::Default),
                "Default browser · a tab in your usual browser",
            ),
        ];
        let current = options
            .iter()
            .find(|(mode, _)| *mode == self.prefs.browser_mode)
            .map_or(from_file, |(_, label)| label);
        let idle = !self.session.is_active();
        let mut choice = self.prefs.browser_mode;
        ui.add_enabled_ui(idle, |ui| {
            egui::ComboBox::from_id_salt("browser-mode")
                .width(ui.available_width() - 20.0)
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (mode, label) in options {
                        ui.selectable_value(&mut choice, mode, label);
                    }
                });
        })
        .response
        .on_disabled_hover_text("Disconnect to change the browser.");
        if choice != self.prefs.browser_mode {
            self.prefs.browser_mode = choice;
            self.apply_browser_mode();
        }
    }

    fn notifications_section(&mut self, ui: &mut egui::Ui) {
        section(ui, "Notifications");
        ui.checkbox(
            &mut self.prefs.notifications,
            "Notify me when plan usage passes 80 % and 95 %, and when the connection drops",
        );
    }

    fn configuration_section(&mut self, ui: &mut egui::Ui) {
        section(ui, "Connection settings (config.toml)");
        path_label(ui, &self.config_path.display().to_string());
        ui.horizontal(|ui| {
            if ui.button("Open in editor").clicked()
                && let Err(err) = desktop::open_path(&self.config_path)
            {
                self.session.log(format!("{err:#}"));
            }
            let idle = !self.session.is_active();
            if ui
                .add_enabled(idle, egui::Button::new("Reload"))
                .on_hover_text("Read config.toml again after editing it")
                .on_disabled_hover_text("Disconnect to reload the configuration.")
                .clicked()
            {
                self.reload_config();
            }
        });
    }

    fn about_section(&mut self, ui: &mut egui::Ui) {
        section(ui, "About");
        ui.label(format!(
            "Claude Science Launcher {VERSION} · {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
        ui.checkbox(
            &mut self.prefs.check_for_updates,
            "Check for a new version once a day",
        );
        ui.horizontal(|ui| {
            if ui.button("Check for updates").clicked() {
                self.check_for_updates();
            }
            ui.label(RichText::new(self.update_status_text()).small().weak());
        });
        if ui
            .button("Copy diagnostics")
            .on_hover_text(
                "Version, system, target and the recent log (already redacted), for support",
            )
            .clicked()
        {
            let text = self.diagnostics_report();
            self.copy_to_clipboard(text, "diagnostics");
        }
    }

    /// A support summary without secrets: the log is redacted as it is recorded and never
    /// names the jump host.
    fn diagnostics_report(&self) -> String {
        const LOG_LINES: usize = 200;
        let target = self.target().map_or_else(
            || "none".to_owned(),
            |target| format!("{} ({})", target.name, self.route_short(target)),
        );
        let skip = self.session.logs.len().saturating_sub(LOG_LINES);
        let log = self.session.logs[skip..].join("\n");
        format!(
            "Claude Science Launcher {VERSION}\nSystem: {} {}\nConfig: {}\nTarget: {target}\n\
             State: {:?}\nBrowser: {}\n\nRecent log:\n{log}\n",
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.config_path.display(),
            self.session.state,
            self.browser_mode_label(),
        )
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(title).small().strong().weak());
    ui.add_space(3.0);
}

/// A path on one line: truncated with "…" when too long, full text on hover.
fn path_label(ui: &mut egui::Ui, path: &str) {
    ui.add(
        egui::Label::new(RichText::new(path).monospace().small())
            .truncate()
            .selectable(true),
    )
    .on_hover_text(path);
}
