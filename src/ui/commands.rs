//! Commands screen: search, add, expand, edit, and remove triggers.

use crate::app::FlickApp;
use crate::theme;
use egui::{Color32, RichText};
use elegance::{Accent, TextInput};

impl FlickApp {
    pub(crate) fn show_commands(&mut self, ui: &mut egui::Ui) {
        let mut add_open = false;

        theme::page_header(
            ui,
            "Commands",
            "Every trigger that turns typed text into something better.",
            |ui| {
                if theme::primary_button(ui, "+ New command").clicked() {
                    add_open = true;
                    self.add_kind = 0;
                    self.add_trigger.clear();
                    self.add_prompt.clear();
                    self.add_value.clear();
                }
                theme::badge(
                    ui,
                    &format!("{} commands", self.commands.len()),
                    theme::MUTED,
                    theme::INPUT_BG,
                );
            },
        );

        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.add(
                TextInput::new(&mut self.search)
                    .hint("Search triggers, prompts, and replacements")
                    .desired_width(240.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme::faint(
                    ui,
                    &format!("Type {} after your text to run one.", self.cfg.prefix),
                );
            });
        });

        ui.add_space(10.0);

        let query = self.search.trim().to_lowercase();
        let mut visible: Vec<usize> = Vec::new();
        for (index, command) in self.commands.iter().enumerate() {
            let haystack = format!(
                "{}{}{}",
                command.trigger.to_lowercase(),
                command.prompt.to_lowercase(),
                command.value.to_lowercase()
            );
            if query.is_empty() || haystack.contains(&query) {
                visible.push(index);
            }
        }

        if self.commands.is_empty() {
            theme::card().show(ui, |ui| {
                theme::empty_state(
                    ui,
                    "No commands yet",
                    "Add an AI command for a prompt, or a local command for fixed text.",
                );
                ui.vertical_centered(|ui| {
                    if theme::primary_button(ui, "+ New command").clicked() {
                        add_open = true;
                        self.add_kind = 0;
                        self.add_trigger.clear();
                        self.add_prompt.clear();
                        self.add_value.clear();
                    }
                });
            });
            return;
        }

        for &index in &visible {
            self.command_row(ui, index);
            ui.add_space(10.0);
        }

        if visible.is_empty() {
            theme::card().show(ui, |ui| {
                theme::empty_state(
                    ui,
                    "Nothing matches",
                    "Try a different search, or add a new command.",
                );
            });
        }
    }

    fn command_row(&mut self, ui: &mut egui::Ui, index: usize) {
        let expanded = self.expanded.get(index).copied().unwrap_or(false);
        let kind = self.commands[index].command_kind();
        let valid = self.commands[index].is_valid();
        let trigger_label = format!("{}{}", self.cfg.prefix, self.commands[index].trigger);

        theme::card().show(ui, |ui| {
            if expanded {
                ui.label(
                    RichText::new(trigger_label.clone())
                        .size(13.0)
                        .family(theme::semibold())
                        .color(theme::TEXT),
                );
                ui.add_space(8.0);

                let mut trigger = self.commands[index].trigger.clone();
                let mut trigger_changed = false;
                ui.horizontal(|ui| {
                    ui.label(theme::label("Trigger"));
                    let response = ui.add(
                        TextInput::new(&mut trigger)
                            .hint("e.g. fix")
                            .desired_width(150.0),
                    );
                    if response.changed() {
                        trigger_changed = true;
                    }
                });
                ui.add_space(8.0);

                let mut kind_idx = match kind {
                    crate::config::CommandKind::Ai => 0usize,
                    crate::config::CommandKind::Local => 1,
                    crate::config::CommandKind::Shell => 2,
                };
                let mut kind_changed = false;
                ui.add(
                    elegance::SegmentedControl::new(
                        &mut kind_idx,
                        ["AI command", "Local text", "Shell"],
                    )
                    .accent(Accent::Amber),
                );
                let new_kind = match kind_idx {
                    0 => crate::config::CommandKind::Ai,
                    1 => crate::config::CommandKind::Local,
                    _ => crate::config::CommandKind::Shell,
                };
                let current_kind_idx = match kind {
                    crate::config::CommandKind::Ai => 0usize,
                    crate::config::CommandKind::Local => 1,
                    crate::config::CommandKind::Shell => 2,
                };
                if kind_idx != current_kind_idx {
                    kind_changed = true;
                }
                if kind_changed {
                    self.commands[index].set_kind(new_kind);
                }

                ui.add_space(8.0);
                let mut value = self.commands[index].value.clone();
                let mut value_changed = false;
                let mut prompt = self.commands[index].prompt.clone();
                let mut prompt_changed = false;
                if new_kind == crate::config::CommandKind::Ai {
                    ui.add(
                        elegance::TextArea::new(&mut prompt)
                            .label("Prompt")
                            .hint("Rewrite this text to be clearer")
                            .rows(3)
                            .desired_width(ui.available_width()),
                    );
                    if prompt != self.commands[index].prompt {
                        prompt_changed = true;
                    }
                } else {
                    ui.add(
                        elegance::TextArea::new(&mut value)
                            .label(if new_kind == crate::config::CommandKind::Local {
                                "Replacement text"
                            } else {
                                "Shell command"
                            })
                            .hint("Text inserted in place of the trigger")
                            .rows(3)
                            .desired_width(ui.available_width()),
                    );
                    if value != self.commands[index].value {
                        value_changed = true;
                    }
                }
                if trigger_changed && !trigger.trim().is_empty() && trigger != self.commands[index].trigger
                {
                    self.commands[index].trigger = trigger.trim().to_string();
                }
                if prompt_changed {
                    self.commands[index].prompt = prompt;
                }
                if value_changed {
                    self.commands[index].value = value;
                }
            } else {
                ui.horizontal(|ui| {
                    theme::badge(
                        ui,
                        &format!("{}{}", self.cfg.prefix, self.commands[index].trigger),
                        theme::AMBER,
                        theme::amber_dim(),
                    );
                    let (label, fg, bg) = match kind {
                        crate::config::CommandKind::Ai => (
                            "AI",
                            theme::BLUE,
                            Color32::from_rgba_unmultiplied(106, 168, 255, 28),
                        ),
                        crate::config::CommandKind::Local => (
                            "Local",
                            theme::GREEN,
                            Color32::from_rgba_unmultiplied(74, 201, 128, 26),
                        ),
                        crate::config::CommandKind::Shell => (
                            "Shell",
                            theme::MUTED,
                            Color32::from_rgba_unmultiplied(154, 166, 181, 24),
                        ),
                    };
                    theme::badge(ui, label, fg, bg);
                    if !valid {
                        theme::badge(
                            ui,
                            "Empty",
                            theme::RED,
                            Color32::from_rgba_unmultiplied(244, 104, 104, 26),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, theme::Icon::ChevronDown, "Expand").clicked() {
                            self.expanded[index] = true;
                        }
                        if theme::icon_button(ui, theme::Icon::Trash, "Remove command").clicked() {
                            self.pending_delete = Some(index);
                        }
                    });
                });
                ui.add_space(8.0);
                let preview = if kind == crate::config::CommandKind::Ai {
                    self.commands[index].prompt.clone()
                } else {
                    self.commands[index].value.clone()
                };
                ui.label(
                    RichText::new(theme::truncate(&preview.replace('\n', " "), 140))
                        .size(12.0)
                        .color(theme::FAINT),
                );
            }
        });
        self.expanded[index] = expanded;
    }
}
