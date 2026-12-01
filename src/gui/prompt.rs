//! Dialog for questions the connection worker waits on: the SSH key passphrase, the account
//! password (password sign-in) and trust in an unknown host key. Cancelling answers "no"; the worker then fails with a clear error.

use super::GuiApp;
use super::theme::palette;
use crate::prompt::{Answer, Question};
use eframe::egui::{self, Align, CornerRadius, Frame, Key, Layout, Margin, RichText};
use zeroize::Zeroize;

const WIDTH: f32 = 460.0;

impl GuiApp {
    pub(super) fn prompt_dialog(&mut self, ctx: &egui::Context) {
        let Some(question) = self.session.pending_prompt.clone() else {
            return;
        };
        let frame = Frame::popup(&ctx.global_style())
            .corner_radius(CornerRadius::same(11))
            .inner_margin(Margin::same(18));
        let response = egui::Modal::new(egui::Id::unique("worker-prompt"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                match &question {
                    Question::Passphrase { key } => self.secret_form(
                        ui,
                        "SSH key passphrase",
                        "Your SSH key is protected with a passphrase:",
                        key,
                        "Passphrase",
                        Some(
                            "Tip: add the key to ssh-agent (ssh-add) and the launcher will not \
                             ask again.",
                        ),
                    ),
                    Question::Password { account } => self.secret_form(
                        ui,
                        "Sign in",
                        "Enter your password for",
                        account,
                        "Password",
                        None,
                    ),
                    Question::TrustHost {
                        host,
                        key_type,
                        fingerprint,
                    } => trust_form(ui, host, key_type, fingerprint),
                }
            });
        let should_close = response.should_close();
        let answer = response.inner.or_else(|| {
            should_close.then_some(match question {
                Question::Passphrase { .. } | Question::Password { .. } => {
                    Answer::Secret { secret: None }
                }
                Question::TrustHost { .. } => Answer::TrustHost { trust: false },
            })
        });
        if let Some(answer) = answer {
            self.prompt_input.zeroize();
            self.session.answer(answer);
        }
    }

    /// A masked single-field form for a passphrase or password.
    fn secret_form(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        text: &str,
        subject: &str,
        hint: &str,
        tip: Option<&str>,
    ) -> Option<Answer> {
        ui.label(RichText::new(title).size(16.0).strong());
        ui.add_space(8.0);
        ui.label(text);
        ui.label(RichText::new(subject).monospace().small());
        ui.add_space(10.0);
        let field = ui.add(
            egui::TextEdit::singleline(&mut *self.prompt_input)
                .password(true)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
        if !field.has_focus() {
            field.request_focus();
        }
        // The dialog is modal, so Enter can only mean "Unlock".
        let submitted = ui.input(|input| input.key_pressed(Key::Enter));
        if let Some(tip) = tip {
            ui.add_space(6.0);
            ui.label(RichText::new(tip).small().weak());
        }
        ui.add_space(12.0);
        let mut answer = None;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("OK").strong())
                            .fill(palette(ui.ctx()).accent_fill),
                    )
                    .clicked()
                    || submitted
                {
                    answer = Some(Answer::Secret {
                        secret: Some(self.prompt_input.as_str().to_owned()),
                    });
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(Answer::Secret { secret: None });
                }
            });
        });
        answer
    }
}

fn trust_form(ui: &mut egui::Ui, host: &str, key_type: &str, fingerprint: &str) -> Option<Answer> {
    ui.label(RichText::new("Unknown server").size(16.0).strong());
    ui.add_space(8.0);
    ui.label(format!(
        "This is the first connection to {host}. Its identity cannot be confirmed automatically."
    ));
    ui.add_space(8.0);
    ui.label(RichText::new(key_type).small().weak());
    ui.label(RichText::new(fingerprint).monospace());
    ui.add_space(8.0);
    ui.label(
        RichText::new(
            "Compare this fingerprint with the one your administrator gave you. If they match, \
             the key is saved to known_hosts and you will not be asked again. If you are not \
             sure, cancel.",
        )
        .small()
        .weak(),
    );
    ui.add_space(12.0);
    let mut answer = None;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(RichText::new("Trust and connect").strong())
                        .fill(palette(ui.ctx()).accent_fill),
                )
                .clicked()
            {
                answer = Some(Answer::TrustHost { trust: true });
            }
            if ui.button("Cancel").clicked() {
                answer = Some(Answer::TrustHost { trust: false });
            }
        });
    });
    answer
}
