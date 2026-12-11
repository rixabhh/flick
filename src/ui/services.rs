//! Services screen: pick a provider, fetch its live model catalog, and manage keys.

use crate::app::{FlickApp, FetchState, TestState};
use crate::config;
use crate::providers;
use crate::shared;
use crate::theme;
use egui::{Color32, RichText};
use elegance::TextInput;

impl FlickApp {
    pub(crate) fn show_services(&mut self, ui: &mut egui::Ui) {
        let mut changed_provider = false;
        let mut picked_provider = self.cfg.provider.clone();

        let mut test_connection_clicked = false;

        theme::page_header(
            ui,
            "Services",
            "Connect the words transformer.",
            |ui| {
                let keys = self
                    .cfg
                    .api_keys
                    .iter()
                    .filter(|k| !k.trim().is_empty())
                    .count();
                theme::status_pill(
                    ui,
                    &format!("{keys} {}", if keys == 1 { "key" } else { "keys" }),
                    if keys == 0 { theme::AMBER } else { theme::GREEN },
                );
            },
        );

        ui.add_space(6.0);

        theme::card().show(ui, |ui| {
            ui.label(theme::section("Service"));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::label("Provider"));
                egui::ComboBox::from_id_salt("flick_provider")
                    .selected_text(picked_provider.clone())
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        for provider in providers::all() {
                            let response = ui.selectable_value(
                                &mut picked_provider,
                                provider.id.to_string(),
                                provider.label,
                            );
                            if response.clicked() {
                                changed_provider = true;
                            }
                        }
                    });
                ui.add_space(10.0);
                if let Some(provider) = providers::by_id(&self.cfg.provider) {
                    if !provider.signup_url.is_empty() {
                        ui.add(
                            egui::Hyperlink::from_label_and_url(
                                RichText::new("Get a free key").size(11.5).color(theme::AMBER),
                                provider.signup_url,
                            ),
                        );
                    }
                }
            });
            ui.add_space(6.0);
            if let Some(provider) = providers::by_id(&self.cfg.provider) {
                ui.label(RichText::new(provider.note).size(11.5).color(theme::FAINT));
            }
            if self.cfg.provider == "custom" {
                ui.add_space(8.0);
                ui.add(
                    TextInput::new(&mut self.cfg.endpoint)
                        .label("Endpoint URL")
                        .hint("https://api.example.com/v1")
                        .desired_width(ui.available_width()),
                );
            }
        });

        if changed_provider {
            self.provider_idx = crate::app::provider_index(&picked_provider);
            self.cfg.provider = picked_provider.clone();
            self.cfg.model = config::default_model_for(&self.cfg.provider).to_string();
            self.model_options.clear();
            self.model_state = FetchState::Idle;
        }

        ui.add_space(14.0);

        let mut load_models_clicked = false;
        let mut test_connection_clicked = false;
        theme::card().show(ui, |ui| {
            ui.label(theme::section("Model"));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::label("Model"));
                ui.add(
                    TextInput::new(&mut self.cfg.model)
                        .label("Model name")
                        .hint("Type a model name, or load the catalog")
                        .desired_width((ui.available_width() - 56.0).max(180.0)),
                );
                if theme::icon_button(ui, theme::Icon::Refresh, "Refresh catalog").clicked() {
                    load_models_clicked = true;
                }
            });

            if !self.model_options.is_empty() {
                ui.add_space(6.0);
                let mut picked = self.cfg.model.clone();
                let mut changed = false;
                egui::ComboBox::from_id_salt("flick_model_pick")
                    .selected_text(picked.clone())
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for model in &self.model_options {
                            let response = ui.selectable_value(&mut picked, model.clone(), model.as_str());
                            if response.clicked() {
                                changed = true;
                            }
                        }
                    });
                if changed {
                    self.cfg.model = picked;
                }
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Load models").clicked() {
                    load_models_clicked = true;
                }
                if theme::secondary_button(ui, "Test connection").clicked() {
                    test_connection_clicked = true;
                }
            });

            ui.add_space(6.0);
            let status_text = match &self.test_state {
                TestState::Idle => String::new(),
                TestState::Loading => "Testing this connection\u{2026}".to_string(),
                TestState::Ok(message) => format!("Connected. {message}"),
                TestState::Error(error) => format!("Could not reach this provider. {error}"),
            };
            let status_color = match &self.test_state {
                TestState::Idle => theme::FAINT,
                TestState::Loading => theme::AMBER,
                TestState::Ok(_) => theme::GREEN,
                TestState::Error(_) => theme::RED,
            };
            if !status_text.is_empty() {
                ui.label(RichText::new(status_text).size(11.5).color(status_color));
            }
        });

        if load_models_clicked {
            self.start_model_fetch();
        }
        if test_connection_clicked {
            self.start_test_connection();
        }

        ui.add_space(14.0);

        let mut remove_key: Option<usize> = None;
        let mut add_key_clicked = false;
        theme::card().show(ui, |ui| {
            ui.label(theme::section("API keys"));
            ui.add_space(6.0);
            ui.label(
                RichText::new("Keys are stored on this device and sent only to your provider.")
                    .size(11.5)
                    .color(theme::FAINT),
            );
            ui.add_space(8.0);

            for (index, key) in self.cfg.api_keys.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(
                        TextInput::new(key)
                            .password(true)
                            .revealable(true)
                            .hint("Paste an API key")
                            .desired_width((ui.available_width() - 96.0).max(180.0)),
                    );
                    if theme::icon_button(ui, theme::Icon::Trash, "Remove key").clicked() {
                        remove_key = Some(index);
                    }
                });
                ui.add_space(2.0);
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let response = ui.add(
                    TextInput::new(&mut self.new_key)
                        .password(true)
                        .revealable(true)
                        .hint("Add another API key")
                        .desired_width((ui.available_width() - 104.0).max(180.0)),
                );
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if theme::primary_button(ui, "Add key").clicked() || enter {
                    add_key_clicked = true;
                }
            });
        });

        if let Some(index) = remove_key {
            if index < self.cfg.api_keys.len() {
                self.cfg.api_keys.remove(index);
            }
        }
        if add_key_clicked {
            let key = self.new_key.trim().to_string();
            if key.is_empty() {
                self.toast(
                    "Empty key",
                    "Paste a key before adding it.",
                    shared::ToastKind::Warning,
                );
            } else if self.cfg.api_keys.iter().any(|k| k == &key) {
                self.toast(
                    "Already added",
                    "That key is already in the list.",
                    shared::ToastKind::Warning,
                );
            } else {
                self.cfg.api_keys.push(key);
                self.new_key.clear();
                self.toast(
                    "Key added",
                    "Save your changes to apply it.",
                    shared::ToastKind::Success,
                );
            }
        }

        ui.add_space(14.0);
    }
}
