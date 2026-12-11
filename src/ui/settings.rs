//! Settings screen: updates, behavior, trigger, and about.

use crate::app::{spinner_index, spinner_name, FlickApp, UpdateState};
use crate::config::{self, APP_VERSION};
use crate::shared;
use crate::theme;
use egui::RichText;
use elegance::{Accent, Switch, TextInput};

impl FlickApp {
    pub(crate) fn show_settings(&mut self, ui: &mut egui::Ui) {
        let mut check_updates = false;
        let install_info = None;

        theme::page_header(
            ui,
            "Settings",
            "Behavior, updates, and the little things in between.",
            |ui| {
                ui.label(
                    RichText::new(format!("Flick v{APP_VERSION}")).size(12.0).color(theme::FAINT),
                );
            },
        );

        ui.add_space(6.0);

        theme::card().show(ui, |ui| {
            ui.label(theme::section("Updates"));
            ui.add_space(6.0);
            ui.label(
                RichText::new("Automatic updates will connect to the Flick GitHub repository.")
                    .size(12.0)
                    .color(theme::MUTED),
            );
            ui.add_space(8.0);
            if theme::secondary_button(ui, "Check for updates").clicked() {
                check_updates = true;
            }
            if let UpdateState::Checking = &self.update_state {
                theme::faint(
                    ui,
                    &format!(
                        "{} Checking",
                        theme::dots_frame(self.started.elapsed().as_secs_f64())
                    ),
                );
            }
        });

        ui.add_space(14.0);

        theme::card().show(ui, |ui| {
            ui.label(theme::section("AI behaviour"));
            ui.add_space(6.0);
            let mut temperature = self.cfg.temperature;
            ui.add(
                egui::Slider::new(&mut temperature, 0.0..=2.0)
                    .text("Temperature"),
            );
            self.cfg.temperature = temperature;
            ui.add_space(6.0);
            let mut key_delay = self.cfg.key_delay as f32;
            ui.add(
                egui::Slider::new(&mut key_delay, 30.0..=500.0)
                    .text("Keystroke delay")
                    .suffix(" ms"),
            );
            self.cfg.key_delay = key_delay.round() as u32;
            theme::faint(
                ui,
                "How long Flick waits between synthetic keystrokes. Raise it for slow remote desktops.",
            );
        });

        ui.add_space(14.0);

        theme::card().show(ui, |ui| {
            ui.label(theme::section("Trigger"));
            ui.add_space(6.0);
            ui.add(
                TextInput::new(&mut self.cfg.prefix)
                    .label("Prefix")
                    .hint("!")
                    .desired_width(110.0),
            );
            ui.add_space(8.0);
            let mut paused = self.paused;
            if ui
                .add(
                    Switch::new(&mut paused, "Pause all triggers")
                        .accent(Accent::Amber),
                )
                .changed()
            {
                self.set_paused(paused);
            }
        });

        ui.add_space(14.0);

        theme::card().show(ui, |ui| {
            ui.label(theme::section("About"));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                theme::logo(ui, &self.logo, 26.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Flick")
                            .size(15.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.label(
                        RichText::new(format!("Version {APP_VERSION}"))
                            .size(11.0)
                            .color(theme::FAINT),
                    );
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Flick watches raw keyboard input, keeps a short rolling buffer, and runs your command when a trigger appears at the end of the buffer. Text is read from the focused field through the clipboard, transformed, then written back in place.",
                )
                .size(11.5)
                .color(theme::MUTED),
            );
        });

        if check_updates {
            self.start_update_check();
        }
        if let Some(info) = install_info {
            self.start_install(info);
        }
    }
}
