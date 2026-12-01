//! Overview, Configuration and Diagnostics tabs.

use super::logs::log_feed;
use super::theme::palette;
use super::widgets::{card, connection_step, key_value, status_metric};
use super::{ConnectionState, GuiApp, Tab, local_app_port_for, local_sandbox_port_for};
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

        ui.columns(3, |cols| {
            card(&mut cols[0], "Target", |ui| {
                key_value(ui, "Server", &target.server);
                key_value(ui, "Host", &host);
                key_value(ui, "User", &target.user);
                key_value(ui, "Route", &self.route_short(target));
                key_value(ui, "Remote ports", &remote_ports);
                key_value(ui, "Local ports", &local_ports);
            });

            card(&mut cols[1], "Connection", |ui| {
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
                    &local_ports,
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

            card(&mut cols[2], "Claude Science", |ui| {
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
        });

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
            ui.columns(4, |cols| {
                status_metric(
                    &mut cols[0],
                    "State",
                    match self.session.state {
                        ConnectionState::Connected => "Connected",
                        ConnectionState::Connecting => "Connecting…",
                        ConnectionState::Error => "Error",
                        ConnectionState::Disconnected => "Ready",
                    },
                    state_color,
                );
                status_metric(&mut cols[1], "Local endpoint", &endpoint, status_text_color);
                status_metric(&mut cols[2], "Browser", browser_status, browser_open_color);
                let duration = self.session.connected_since.map_or_else(
                    || "—".to_owned(),
                    |start| super::widgets::human_duration(start.elapsed()),
                );
                status_metric(&mut cols[3], "Connected for", &duration, status_text_color);
            });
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
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").color(color).strong());
                    ui.vertical(|ui| {
                        ui.label(RichText::new(text).strong());
                        ui.label(
                            RichText::new(
                                "The browser stays open; Claude Science continues once the \
                                 tunnel is back.",
                            )
                            .small()
                            .weak(),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if ui.button("Cancel").clicked() {
                            self.disconnect();
                        }
                        if reconnect.due.is_some()
                            && ui
                                .add(
                                    egui::Button::new("Reconnect now")
                                        .fill(palette(ui.ctx()).accent_fill),
                                )
                                .clicked()
                        {
                            self.session.reconnect_now();
                        }
                    });
                });
            });
        ui.add_space(10.0);
    }

    pub(super) fn configuration(ui: &mut egui::Ui, target: &Target) {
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
                    "Configuration is read-only here. Edit config.toml directly for now.",
                )
                .small()
                .weak(),
            );
        });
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
