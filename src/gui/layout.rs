//! Window chrome: top bar, sidebar and target header.

use super::theme::{ACCENT, ACCENT_HOVER, ACCENT_MUTED, DANGER, ThemeMode};
use super::{ConnectionState, GuiApp, Tab, VERSION};
use crate::config::Target;
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke};

impl GuiApp {
    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui) {
        Frame::NONE
            .inner_margin(Margin::symmetric(18, 8))
            .show(ui, |ui| {
                ui.set_min_height(58.0);
                ui.horizontal(|ui| {
                    Frame::NONE
                        .fill(ACCENT_MUTED)
                        .stroke(Stroke::new(1.0, Color32::from_rgb(49, 79, 118)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(RichText::new("⚗").size(21.0).color(Color32::WHITE));
                        });
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Claude Science Launcher").size(16.0).strong());
                        ui.label(RichText::new(format!("v{VERSION}")).size(9.5).weak());
                    });
                    ui.add_space(16.0);
                    let state_text = match self.session.state {
                        ConnectionState::Connected => "Connected",
                        ConnectionState::Connecting => "Connecting…",
                        ConnectionState::Error => "Connection error",
                        ConnectionState::Disconnected => "Ready",
                    };
                    Frame::NONE
                        .fill(self.session.state.color().linear_multiply(0.12))
                        .stroke(Stroke::new(
                            1.0,
                            self.session.state.color().linear_multiply(0.32),
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("● {state_text}"))
                                    .size(10.5)
                                    .strong()
                                    .color(self.session.state.color()),
                            );
                        });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let usage = ui
                            .add(
                                egui::Button::new(RichText::new("Usage").size(10.5))
                                    .min_size(egui::vec2(52.0, 30.0))
                                    .stroke(Stroke::NONE),
                            )
                            .on_hover_text("Open plan usage limits on claude.ai");
                        if usage.clicked() {
                            self.open_usage_page();
                        }

                        if self.tray.is_some() {
                            let hide = ui
                                .add(
                                    egui::Button::new(RichText::new("Tray").size(10.5))
                                        .min_size(egui::vec2(44.0, 30.0))
                                        .stroke(Stroke::NONE),
                                )
                                .on_hover_text("Hide launcher to system tray");
                            if hide.clicked() {
                                self.hide_to_tray(ui.ctx());
                            }
                        }

                        let quit = ui
                            .add(
                                egui::Button::new("")
                                    .min_size(egui::vec2(32.0, 30.0))
                                    .fill(DANGER)
                                    .stroke(Stroke::new(1.0, Color32::from_rgb(148, 66, 80))),
                            )
                            .on_hover_text("Disconnect and quit");
                        super::widgets::paint_power_icon(
                            ui.painter(),
                            quit.rect.center(),
                            6.5,
                            ui.visuals().strong_text_color(),
                        );
                        if quit.clicked() {
                            self.quit_application(ui.ctx());
                        }

                        let settings = ui
                            .add(
                                egui::Button::new(RichText::new("⚙").size(15.0))
                                    .min_size(egui::vec2(32.0, 30.0))
                                    .stroke(Stroke::NONE),
                            )
                            .on_hover_text("Settings");
                        if settings.clicked() {
                            self.show_settings = true;
                        }

                        let theme_label = match self.prefs.theme {
                            ThemeMode::Dark => "☾",
                            ThemeMode::Light => "☀",
                        };
                        let theme = ui
                            .add(
                                egui::Button::new(RichText::new(theme_label).size(15.0))
                                    .min_size(egui::vec2(32.0, 30.0))
                                    .stroke(Stroke::NONE),
                            )
                            .on_hover_text("Toggle light / dark theme");
                        if theme.clicked() {
                            self.prefs.theme = match self.prefs.theme {
                                ThemeMode::Dark => ThemeMode::Light,
                                ThemeMode::Light => ThemeMode::Dark,
                            };
                            self.apply_theme(ui.ctx());
                        }
                    });
                });
            });
    }

    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("TARGETS")
                .size(10.5)
                .strong()
                .color(ui.visuals().weak_text_color()),
        );
        ui.add_space(7.0);

        let targets = self.config.targets.clone();
        for (idx, target) in targets.iter().enumerate() {
            let selected = self.selected_target == idx;
            let fill = if selected {
                ACCENT_MUTED
            } else {
                Color32::TRANSPARENT
            };
            let stroke = if selected {
                Stroke::new(1.0, Color32::from_rgb(67, 109, 163))
            } else {
                Stroke::new(1.0, Color32::TRANSPARENT)
            };
            Frame::NONE
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(9, 7))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("●").size(10.0).color(
                            if self.session.state == ConnectionState::Connected && selected {
                                self.session.state.color()
                            } else {
                                ui.visuals().weak_text_color()
                            },
                        ));
                        if ui
                            .selectable_label(selected, RichText::new(&target.name).strong())
                            .clicked()
                        {
                            if self.session.state == ConnectionState::Connected {
                                self.disconnect();
                            }
                            self.selected_target = idx;
                            self.tab = Tab::Overview;
                        }
                    });
                    ui.add_space(1.0);
                    ui.label(RichText::new(self.route_short(target)).size(10.0).weak());
                });
            ui.add_space(3.0);
        }

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(9.0);
        ui.label(
            RichText::new("WORKSPACE")
                .size(10.5)
                .strong()
                .color(ui.visuals().weak_text_color()),
        );
        ui.add_space(4.0);
        self.sidebar_tab(ui, Tab::Overview, "Overview");
        self.sidebar_tab(ui, Tab::Configuration, "Configuration");
        self.sidebar_tab(ui, Tab::Diagnostics, "Diagnostics");
        self.sidebar_tab(ui, Tab::Logs, "Logs");

        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            let quit = ui
                .add_sized(
                    [ui.available_width(), 28.0],
                    egui::Button::new(RichText::new("Quit").strong())
                        .fill(DANGER)
                        .stroke(Stroke::new(1.0, Color32::from_rgb(148, 66, 80))),
                )
                .on_hover_text("Disconnect and quit Claude Science Launcher");
            if quit.clicked() {
                self.quit_application(ui.ctx());
            }
            ui.add_space(5.0);
            if ui
                .add_sized(
                    [ui.available_width(), 26.0],
                    egui::Button::new(RichText::new("⚙  Settings").size(11.0))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE),
                )
                .clicked()
            {
                self.show_settings = true;
            }
        });
    }

    pub(super) fn sidebar_tab(&mut self, ui: &mut egui::Ui, tab: Tab, text: &str) {
        let selected = self.tab == tab;
        let fill = if selected {
            ACCENT_MUTED
        } else {
            Color32::TRANSPARENT
        };
        let stroke = if selected {
            Stroke::new(1.0, Color32::from_rgb(67, 109, 163))
        } else {
            Stroke::new(1.0, Color32::TRANSPARENT)
        };
        if ui
            .add_sized(
                [ui.available_width(), 29.0],
                egui::Button::new(RichText::new(text).size(11.0).color(if selected {
                    ui.visuals().strong_text_color()
                } else {
                    ui.visuals().text_color()
                }))
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(7)),
            )
            .clicked()
        {
            self.tab = tab;
        }
        ui.add_space(2.0);
    }

    pub(super) fn header(&mut self, ui: &mut egui::Ui, target: &Target) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(&target.name).size(22.0).strong());
                ui.add_space(1.0);
                ui.label(
                    RichText::new(format!(
                        "Claude Science · {} · user {}",
                        target.server, target.user
                    ))
                    .size(11.5)
                    .color(ui.visuals().weak_text_color()),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let connected = self.session.state == ConnectionState::Connected;
                let connecting = self.session.state == ConnectionState::Connecting;
                let errored = self.session.state == ConnectionState::Error;
                let label = if connected {
                    "Disconnect"
                } else if connecting {
                    "Connecting…"
                } else if errored {
                    "Retry"
                } else {
                    "Connect"
                };
                let button = egui::Button::new(RichText::new(label).size(11.5).strong())
                    .min_size(egui::vec2(if connected { 96.0 } else { 88.0 }, 31.0))
                    .fill(if connected {
                        ui.visuals().faint_bg_color
                    } else {
                        ACCENT
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if connected {
                            ui.visuals().window_stroke().color
                        } else {
                            ACCENT_HOVER
                        },
                    ));
                let response = ui.add_enabled(!connecting, button);
                if response.clicked() {
                    if connected {
                        self.disconnect();
                    } else {
                        self.start_connection();
                    }
                }
            });
        });
        ui.add_space(9.0);
        ui.separator();
        ui.add_space(8.0);
    }
}
