//! Home screen: the week's numbers, the seven-day chart, and recent activity.

use crate::app::{top_commands_for, FlickApp};
use crate::date::LocalDate;
use crate::theme;
use egui::{Color32, RichText};
use std::collections::BTreeMap;

impl FlickApp {
    pub(crate) fn show_home(&mut self, ui: &mut egui::Ui) {
        let today = LocalDate::today();
        let days = self.analytics.last_days(today, 7);
        let week_total = self.analytics.total_in(&days);
        let month_total = self.analytics.month_total(today);
        let top = self.analytics.top_this_month(today);
        let top_name = top.as_ref().map(|(name, _)| name.as_str()).unwrap_or("");
        let top_count = top.as_ref().map(|(_, count)| *count).unwrap_or(0);

        let (status, status_color) = if self.processing {
            ("Processing", theme::AMBER)
        } else if self.paused {
            ("Paused", theme::AMBER)
        } else {
            ("Listening", theme::GREEN)
        };
        theme::page_header(
            ui,
            "Home",
            "Your words, transformed.",
            |ui| {
                theme::status_pill(ui, status, status_color);
            },
        );

        ui.add_space(6.0);

        ui.columns(3, |columns| {
            theme::card().show(&mut columns[0], |ui| {
                ui.label(theme::label("Commands this month"));
                ui.add_space(6.0);
                ui.label(theme::value(theme::format_count(month_total), 26.0));
                ui.add_space(2.0);
                theme::faint(ui, "text transformed so far");
            });
            theme::card().show(&mut columns[1], |ui| {
                ui.label(theme::label("Most used this month"));
                ui.add_space(6.0);
                if top_name.is_empty() {
                    ui.label(
                        RichText::new("Nothing yet")
                            .size(20.0)
                            .color(theme::FAINT),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Run your first command to start the clock here.")
                            .size(11.0)
                            .color(theme::FAINT),
                    );
                } else {
                    ui.label(
                        RichText::new(format!("{}{}", self.cfg.prefix, top_name))
                            .size(16.0)
                            .color(theme::AMBER),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(format!("{} uses", theme::format_count(top_count)))
                            .size(11.0)
                            .color(theme::FAINT),
                    );
                }
            });
            theme::card().show(&mut columns[2], |ui| {
                ui.label(theme::label("Last 7 days"));
                ui.add_space(6.0);
                ui.label(theme::value(theme::format_count(week_total), 26.0));
                ui.add_space(2.0);
                ui.label(
                    RichText::new(if week_total == 0 {
                        "No activity yet"
                    } else {
                        "commands in the last seven days"
                    })
                    .size(11.0)
                    .color(theme::FAINT),
                );
            });
        });

        ui.add_space(14.0);

        let order = top_commands_for(&days);
        theme::card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::section("Last 7 days"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{week_total} total"))
                            .size(11.0)
                            .color(theme::FAINT),
                    );
                });
            });
            ui.add_space(10.0);
            if order.is_empty() {
                theme::empty_state(ui, "No commands yet", "Run a command and it will show up here.");
            } else {
                theme::stacked_chart(ui, &days, &order, 150.0);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    for name in &order {
                        let color = theme::command_color(name);
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 3.5, color);
                        ui.label(
                            RichText::new(format!("{}{}", self.cfg.prefix, name))
                                .size(11.0)
                                .color(theme::MUTED),
                        );
                        ui.add_space(10.0);
                    }
                });
            }
        });

        ui.add_space(14.0);

        theme::card().show(ui, |ui| {
            ui.label(theme::section("Recent activity"));
            ui.add_space(8.0);
            if self.logs.is_empty() {
                ui.label(
                    RichText::new("Flick keeps a short trail of everything it does here.")
                        .size(12.0)
                        .color(theme::FAINT),
                );
            }
            for line in self.logs.iter().rev().take(6) {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 3.0, theme::level_color(line.level));
                    ui.label(
                        RichText::new(&line.time)
                            .size(10.5)
                            .monospace()
                            .color(theme::FAINT),
                    );
                    ui.label(RichText::new(&line.text).size(11.5).color(theme::MUTED));
                });
                ui.add_space(6.0);
            }
        });
    }
}
