//! Overview, Configuration and Diagnostics tabs.

use super::logs::log_feed;
use super::setup::{ConfigForm, SetupForm};
use super::theme::palette;
use super::widgets::{card, connection_step, key_value, status_metric};
use super::{ConnectionState, GuiApp, Tab, is_compact, local_app_port_for, local_sandbox_port_for};
use crate::config::{RouteType, Target};
use eframe::egui::{self, Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke};

impl GuiApp {
    pub(super) fn overview(&mut self, ui: &mut egui::Ui, target: &Target) {
        let server_info = self.config.server_for(target).ok();
        let host = server_info.as_ref().map_or_else(
            || "—".to_owned(),
            |server| format!("{}:{}", server.host, server.ssh_port),
        );
        let remote_ports = format!(
            "{} / {}",
            target.remote_app_port, target.remote_sandbox_port
        );
        let local_ports = format!(
            "{} / {}",
            local_app_port_for(target),
            local_sandbox_port_for(target)
        );
        let endpoint = self
            .session
            .local_url
            .clone()
            .unwrap_or_else(|| "—".to_owned());
        let browser_status = if self.session.browser_opened {
            "Open"
        } else {
            "Closed"
        };

        self.reconnect_banner(ui);
        self.update_banner(ui);

        if self.session.state == ConnectionState::Error
            && let Some(notice) = self.session.error_notice.clone()
        {
            let error_color = self.session.state.color(palette(ui.ctx()));
            Frame::NONE
                .fill(palette(ui.ctx()).error_bg)
                .stroke(Stroke::new(1.0, palette(ui.ctx()).danger_stroke))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(13, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("●").color(error_color).strong());
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&notice.title).strong());
                            ui.add(egui::Label::new(RichText::new(&notice.detail).small()));
                            if let Some(action) = &notice.action {
                                ui.add_space(2.0);
                                ui.add(egui::Label::new(RichText::new(action).small().weak()));
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Retry").strong())
                                        .fill(palette(ui.ctx()).accent_fill),
                                )
                                .clicked()
                            {
                                self.start_connection();
                            }
                            if ui.add(egui::Button::new("Logs")).clicked() {
                                self.tab = Tab::Logs;
                            }
                        });
                    });
                });
            ui.add_space(10.0);
        }

        // Side by side on a wide window, stacked on a phone held upright.
        if is_compact(ui.ctx()) {
            self.target_card(ui, target, &host, &remote_ports, &local_ports);
            ui.add_space(11.0);
            self.connection_card(ui, target, &local_ports);
            ui.add_space(11.0);
            self.claude_science_card(ui, target, browser_status);
        } else {
            ui.columns(3, |cols| {
                self.target_card(&mut cols[0], target, &host, &remote_ports, &local_ports);
                self.connection_card(&mut cols[1], target, &local_ports);
                self.claude_science_card(&mut cols[2], target, browser_status);
            });
        }

        ui.add_space(11.0);
        card(ui, "Status", |ui| {
            // Capture immutable visual values before `columns` mutably borrows `ui`.
            let status_text_color = ui.visuals().text_color();
            let state_color = self.session.state.color(palette(ui.ctx()));
            let browser_open_color = if self.session.browser_opened {
                palette(ui.ctx()).success
            } else {
                ui.visuals().weak_text_color()
            };
            let state = match self.session.state {
                ConnectionState::Connected => "Connected",
                ConnectionState::Connecting => "Connecting…",
                ConnectionState::Error => "Error",
                ConnectionState::Disconnected => "Ready",
            };
            let duration = self.session.connected_since.map_or_else(
                || "—".to_owned(),
                |start| super::widgets::human_duration(start.elapsed()),
            );
            let metrics = [
                ("State", state, state_color),
                ("Local endpoint", endpoint.as_str(), status_text_color),
                ("Browser", browser_status, browser_open_color),
                ("Connected for", duration.as_str(), status_text_color),
            ];
            // Four in a row on a wide window, two rows of two on a phone.
            let per_row = if is_compact(ui.ctx()) {
                2
            } else {
                metrics.len()
            };
            for row in metrics.chunks(per_row) {
                ui.columns(per_row, |cols| {
                    for (col, &(label, value, color)) in cols.iter_mut().zip(row) {
                        status_metric(col, label, value, color);
                    }
                });
            }
        });

        self.usage_card(ui);

        ui.add_space(11.0);
        card(ui, "Recent activity", |ui| {
            if self.session.logs.is_empty() {
                ui.label(RichText::new("No activity yet.").weak());
            } else {
                log_feed(ui, &self.session.logs, false, 180.0);
            }
        });
    }

    fn target_card(
        &self,
        ui: &mut egui::Ui,
        target: &Target,
        host: &str,
        remote_ports: &str,
        local_ports: &str,
    ) {
        card(ui, "Target", |ui| {
            key_value(ui, "Server", &target.server);
            key_value(ui, "Host", host);
            key_value(ui, "User", &target.user);
            key_value(ui, "Route", &self.route_short(target));
            key_value(ui, "Remote ports", remote_ports);
            key_value(ui, "Local ports", local_ports);
        });
    }

    fn connection_card(&self, ui: &mut egui::Ui, target: &Target, local_ports: &str) {
        card(ui, "Connection", |ui| {
            connection_step(
                ui,
                "Route",
                &self.route_short(target),
                self.session.state == ConnectionState::Connected,
                self.session.state.color(palette(ui.ctx())),
            );
            connection_step(
                ui,
                "SSH transport",
                if self.session.state == ConnectionState::Connected {
                    "Connected"
                } else {
                    "Not connected"
                },
                self.session.state == ConnectionState::Connected,
                self.session.state.color(palette(ui.ctx())),
            );
            connection_step(
                ui,
                "Port forwarding",
                local_ports,
                self.session.state == ConnectionState::Connected,
                self.session.state.color(palette(ui.ctx())),
            );
            connection_step(
                ui,
                "Claude Science",
                if self.session.state == ConnectionState::Connected {
                    "Ready"
                } else {
                    "Offline"
                },
                self.session.state == ConnectionState::Connected,
                self.session.state.color(palette(ui.ctx())),
            );
        });
    }

    fn claude_science_card(&mut self, ui: &mut egui::Ui, target: &Target, browser_status: &str) {
        card(ui, "Claude Science", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("localhost").monospace().strong());
                ui.label(
                    RichText::new(format!(":{}", local_app_port_for(target)))
                        .monospace()
                        .weak(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ready = self.session.state == ConnectionState::Connected;
                    ui.label(
                        RichText::new(if ready { "● Ready" } else { "○ Offline" })
                            .small()
                            .color(if ready {
                                palette(ui.ctx()).success
                            } else {
                                ui.visuals().weak_text_color()
                            }),
                    );
                });
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Scientific workload environment").strong());
            ui.label(
                RichText::new("SSH-backed local access to the remote Claude Science service.")
                    .small()
                    .weak(),
            );
            ui.add_space(9.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Browser").small().weak());
                ui.add_space(12.0);
                ui.label(RichText::new(browser_status).small());
            });
            ui.add_space(7.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Data").small().weak());
                ui.add_space(12.0);
                ui.label(RichText::new(&target.data_dir).small());
            });
            ui.add_space(11.0);
            let open_enabled = self.session.state == ConnectionState::Connected;
            let open_label = if self.session.browser_opened {
                "↗  Focus Claude Science"
            } else {
                "↗  Open Claude Science"
            };
            let button = egui::Button::new(RichText::new(open_label).strong())
                .min_size(egui::vec2(ui.available_width(), 32.0))
                .fill(if open_enabled {
                    palette(ui.ctx()).accent_fill
                } else {
                    ui.visuals().faint_bg_color
                });
            if ui.add_enabled(open_enabled, button).clicked() {
                self.open_claude_science(ui.ctx(), "launcher");
            }
        });
    }

    /// Shown while the launcher reconnects on its own after the connection was lost.
    fn reconnect_banner(&mut self, ui: &mut egui::Ui) {
        let Some(reconnect) = self.session.reconnect else {
            return;
        };
        let text = match reconnect.due {
            Some(due) => format!(
                "Connection lost. Reconnecting in {} s (attempt {})…",
                due.saturating_duration_since(std::time::Instant::now())
                    .as_secs()
                    + 1,
                reconnect.attempt
            ),
            None => format!("Reconnecting (attempt {})…", reconnect.attempt),
        };
        let color = ConnectionState::Connecting.color(palette(ui.ctx()));
        Frame::NONE
            .fill(color.linear_multiply(0.10))
            .stroke(Stroke::new(1.0, color.linear_multiply(0.45)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(13, 10))
            .show(ui, |ui| {
                let detail = RichText::new(
                    "The browser stays open; Claude Science continues once the tunnel is back.",
                )
                .small()
                .weak();
                if is_compact(ui.ctx()) {
                    // A phone: the buttons go under the text instead of beside it.
                    ui.label(RichText::new(text).strong());
                    ui.label(detail);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        self.reconnect_buttons(ui, reconnect.due.is_some(), false);
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("●").color(color).strong());
                        ui.vertical(|ui| {
                            ui.label(RichText::new(text).strong());
                            ui.label(detail);
                        });
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            self.reconnect_buttons(ui, reconnect.due.is_some(), true);
                        });
                    });
                }
            });
        ui.add_space(10.0);
    }

    /// "Reconnect now" (while waiting) and "Cancel", in reading order unless `right_to_left`.
    fn reconnect_buttons(&mut self, ui: &mut egui::Ui, waiting: bool, right_to_left: bool) {
        let now = |ui: &mut egui::Ui| {
            waiting
                && ui
                    .add(egui::Button::new("Reconnect now").fill(palette(ui.ctx()).accent_fill))
                    .clicked()
        };
        let (now_clicked, cancel_clicked) = if right_to_left {
            let cancel = ui.button("Cancel").clicked();
            (now(ui), cancel)
        } else {
            let now_clicked = now(ui);
            (now_clicked, ui.button("Cancel").clicked())
        };
        if cancel_clicked {
            self.disconnect();
        } else if now_clicked {
            self.session.reconnect_now();
        }
    }

    pub(super) fn configuration(&mut self, ui: &mut egui::Ui, target: &Target) {
        card(ui, "Target configuration", |ui| {
            key_value(ui, "Target", &target.name);
            key_value(ui, "Server", &target.server);
            key_value(ui, "User", &target.user);
            key_value(ui, "Route", &target.route);
            key_value(ui, "App port", &target.remote_app_port.to_string());
            key_value(ui, "Sandbox port", &target.remote_sandbox_port.to_string());
            key_value(ui, "Data directory", &target.data_dir);
            key_value(ui, "Claude Science", &target.claude_science);
            ui.separator();
            ui.label(
                RichText::new(
                    "Edit config.toml directly, or set the connection up again (for example \
                     through another jump server).",
                )
                .small()
                .weak(),
            );
        });
        ui.add_space(11.0);
        // Where config.toml cannot be edited (Android), these are the only ways to change it.
        if let Some(form) = self.config_form {
            let note = match form {
                ConfigForm::Replace => {
                    "Replaces config.toml; the old file is kept as config.toml.bak."
                }
                ConfigForm::Add => {
                    "Adds a server; the ones you have stay (the old file is kept as \
                     config.toml.bak)."
                }
            };
            ui.label(RichText::new(note).weak());
            ui.add_space(6.0);
            self.setup_card(ui);
            ui.add_space(6.0);
            if ui
                .add_enabled(!self.session.is_active(), egui::Button::new("Cancel"))
                .clicked()
            {
                self.config_form = None;
            }
        } else {
            let idle = !self.session.is_active();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(idle, egui::Button::new("Add a server…"))
                    .on_hover_text("Set up another server; it appears next to this one.")
                    .on_disabled_hover_text("Disconnect first.")
                    .clicked()
                {
                    self.setup = SetupForm::load(&self.config_path).0;
                    self.config_form = Some(ConfigForm::Add);
                }
                if ui
                    .add_enabled(idle, egui::Button::new("Set up again…"))
                    .on_disabled_hover_text("Disconnect first.")
                    .clicked()
                {
                    self.setup = SetupForm::from_target(&self.config, target);
                    self.config_form = Some(ConfigForm::Replace);
                }
            });
        }
    }

    pub(super) fn diagnostics(&mut self, ui: &mut egui::Ui, target: &Target) {
        card(ui, "Diagnostics", |ui| {
            key_value(ui, "Config", &self.config_path.display().to_string());
            key_value(ui, "Selected target", &target.name);
            key_value(ui, "Route policy", &self.route_short(target));
            key_value(ui, "Selected transport", &self.selected_transport(target));
            ui.add_space(8.0);
            ui.label(RichText::new("Local addresses").strong());
            for ip in &self.local_ips {
                ui.monospace(ip.to_string());
            }
            if let Ok(route) = self.config.route_for(&target.route)
                && route.kind == RouteType::Auto
            {
                ui.add_space(8.0);
                ui.label(RichText::new("Direct CIDRs").strong());
                for cidr in &route.direct_cidrs {
                    ui.monospace(cidr);
                }
            }
        });
    }
}
