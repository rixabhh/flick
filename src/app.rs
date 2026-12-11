//! The eframe application shell: window lifecycle, draft editing, and the
//! chrome shared by all four screens.

use crate::analytics::Analytics;
use crate::config::{self, Command, Config, APP_VERSION, SYSTEM_PROMPT_PREFIX};
use crate::date::LocalDate;
use crate::engine::EngineHandle;
use crate::shared::{self, ActiveToast, LogLine, Shared};
use crate::theme;
use crate::update::{self, UpdateInfo};
use egui::{Color32, CornerRadius, Frame, Margin, RichText, Stroke};
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Services,
    Commands,
    Settings,
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Services => "Services",
            Self::Commands => "Commands",
            Self::Settings => "Settings",
        }
    }
}

pub enum FetchState {
    Idle,
    Loading,
    Loaded,
    Error(String),
}

pub enum UpdateState {
    Idle,
    Checking,
    Ready(Option<UpdateInfo>),
    Downloading,
    Error(String),
    Installed,
}

pub enum TestState {
    Idle,
    Loading,
    Ok(String),
    Error(String),
}

pub struct FlickApp {
    pub(crate) shared: Arc<Mutex<Shared>>,
    pub(crate) engine: EngineHandle,
    pub(crate) page: Page,
    pub(crate) cfg: Config,
    pub(crate) commands: Vec<Command>,
    pub(crate) saved_cfg: Config,
    pub(crate) saved_commands: Vec<Command>,
    pub(crate) synced_revision: u64,
    pub(crate) analytics: Analytics,
    pub(crate) analytics_revision: u64,
    pub(crate) logs: Vec<LogLine>,
    pub(crate) log_revision: u64,
    pub(crate) paused: bool,
    pub(crate) processing: bool,
    pub(crate) toasts: Vec<ActiveToast>,
    pub(crate) logo: egui::TextureHandle,
    pub(crate) hidden: bool,
    pub(crate) closing: bool,
    pub(crate) started: Instant,
    pub(crate) reset_scroll: bool,

    // Services drafts
    pub(crate) provider_idx: usize,
    pub(crate) model_options: Vec<String>,
    pub(crate) model_state: FetchState,
    pub(crate) model_rx: Option<Receiver<Result<Vec<String>, String>>>,
    pub(crate) new_key: String,

    // Commands drafts
    pub(crate) search: String,
    pub(crate) expanded: Vec<bool>,
    pub(crate) expand_all: bool,
    pub(crate) add_open: bool,
    pub(crate) add_kind: usize,
    pub(crate) add_trigger: String,
    pub(crate) add_prompt: String,
    pub(crate) add_value: String,
    pub(crate) pending_delete: Option<usize>,

    // Settings / updates
    pub(crate) update_state: UpdateState,
    pub(crate) update_rx: Option<Receiver<Result<Option<UpdateInfo>, String>>>,
    pub(crate) install_rx: Option<Receiver<Result<String, String>>>,
    pub(crate) test_state: TestState,
    pub(crate) test_rx: Option<Receiver<Result<String, String>>>,
}

impl FlickApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        shared: Arc<Mutex<Shared>>,
        engine: EngineHandle,
    ) -> Self {
        theme::install(&cc.egui_ctx);
        shared::lock(&shared).set_ctx(cc.egui_ctx.clone());
        let logo = load_logo_texture(&cc.egui_ctx);
        let (cfg, commands, analytics, paused, processing, synced_revision) = {
            let s = shared::lock(&shared);
            (
                s.config.clone(),
                s.commands.clone(),
                s.analytics.clone(),
                s.paused,
                s.processing,
                s.revision,
            )
        };
        let provider_idx = provider_index(&cfg.provider);
        let expanded = vec![false; commands.len()];
        Self {
            saved_cfg: cfg.clone(),
            saved_commands: commands.clone(),
            cfg,
            commands,
            shared,
            engine,
            page: Page::Home,
            synced_revision,
            analytics,
            analytics_revision: 0,
            logs: Vec::new(),
            log_revision: 0,
            paused,
            processing,
            toasts: Vec::new(),
            logo,
            hidden: false,
            closing: false,
            started: Instant::now(),
            reset_scroll: false,
            provider_idx,
            model_options: Vec::new(),
            model_state: FetchState::Idle,
            model_rx: None,
            new_key: String::new(),
            search: String::new(),
            expanded,
            expand_all: false,
            add_open: false,
            add_kind: 0,
            add_trigger: String::new(),
            add_prompt: String::new(),
            add_value: String::new(),
            pending_delete: None,
            update_state: UpdateState::Idle,
            update_rx: None,
            install_rx: None,
            test_state: TestState::Idle,
            test_rx: None,
        }
    }

    // ------------------------------------------------------------ data sync

    pub(crate) fn sync(&mut self) {
        let (revision, analytics_revision, log_revision, cfg, commands, analytics, logs, paused, processing, msgs) = {
            let mut s = shared::lock(&self.shared);
            (
                s.revision,
                s.analytics_revision,
                s.log_revision,
                s.config.clone(),
                s.commands.clone(),
                s.analytics.clone(),
                s.logs.iter().cloned().collect::<Vec<_>>(),
                s.paused,
                s.processing,
                s.toasts.drain(..).collect::<Vec<_>>(),
            )
        };

        for msg in msgs {
            self.toasts.push(ActiveToast::new(msg));
            while self.toasts.len() > 4 {
                self.toasts.remove(0);
            }
        }

        if revision != self.synced_revision {
            if !self.is_dirty() {
                self.cfg = cfg;
                self.commands = commands;
                self.saved_cfg = self.cfg.clone();
                self.saved_commands = self.commands.clone();
                self.expanded.resize(self.commands.len(), false);
                if self.provider_idx != provider_index(&self.cfg.provider) {
                    self.provider_idx = provider_index(&self.cfg.provider);
                }
            }
            self.synced_revision = revision;
        }

        if analytics_revision != self.analytics_revision {
            self.analytics = analytics;
            self.analytics_revision = analytics_revision;
        }

        if log_revision != self.log_revision {
            self.logs = logs;
            self.log_revision = log_revision;
        }

        self.paused = paused;
        self.processing = processing;
        self.expanded.resize(self.commands.len(), false);
        self.toasts.retain(|t| !t.expired());
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.cfg.clone().normalized() != self.saved_cfg
            || self.commands != self.saved_commands
    }

    pub(crate) fn set_paused(&mut self, paused: bool) {
        {
            let mut s = shared::lock(&self.shared);
            s.paused = paused;
            s.log(
                if paused {
                    crate::shared::LogLevel::Warn
                } else {
                    crate::shared::LogLevel::Success
                },
                if paused {
                    "Paused. Triggers are ignored."
                } else {
                    "Resumed. Triggers are active."
                },
            );
        }
        self.paused = paused;
        crate::win::notify_tray(
            self.engine.hwnd(),
            "Flick",
            if paused { "Paused." } else { "Active." },
            if paused {
                crate::shared::ToastKind::Warning
            } else {
                crate::shared::ToastKind::Success
            },
        );
    }

    fn request_quit(&mut self) {
        let mut s = shared::lock(&self.shared);
        s.quit = true;
        s.request_repaint();
    }

    pub(crate) fn save_drafts(&mut self) {
        let cfg = self.cfg.clone().normalized();
        if cfg.prefix.trim().is_empty() {
            self.toast("Cannot save", "Choose a trigger prefix.", crate::shared::ToastKind::Error);
            return;
        }
        if cfg.prefix.chars().count() > 4 || cfg.prefix.chars().any(char::is_whitespace) {
            self.toast(
                "Cannot save",
                "The prefix must be 1\u{2013}4 characters with no spaces.",
                crate::shared::ToastKind::Error,
            );
            return;
        }
        if cfg.provider == "custom" && cfg.endpoint.trim().is_empty() {
            self.toast(
                "Cannot save",
                "Add an endpoint URL for the custom service.",
                crate::shared::ToastKind::Error,
            );
            return;
        }
        let mut seen = HashSet::new();
        for command in &self.commands {
            if !command.is_valid() {
                self.toast(
                    "Cannot save",
                    format!("The trigger '{}' has no prompt or replacement text.", command.trigger),
                    crate::shared::ToastKind::Error,
                );
                return;
            }
            if !seen.insert(command.trigger.clone()) {
                self.toast(
                    "Cannot save",
                    format!("The trigger '{}' is used more than once.", command.trigger),
                    crate::shared::ToastKind::Error,
                );
                return;
            }
        }
        if let Err(error) = cfg.save() {
            self.toast("Could not save settings", error, crate::shared::ToastKind::Error);
            return;
        }
        if let Err(error) = config::save_commands(&self.commands) {
            self.toast("Could not save commands", error, crate::shared::ToastKind::Error);
            return;
        }
        {
            let mut s = shared::lock(&self.shared);
            s.apply_config(cfg.clone());
            s.apply_commands(self.commands.clone());
            s.notify(
                "Saved",
                "Your changes are live.",
                crate::shared::ToastKind::Success,
            );
        }
        self.cfg = cfg;
        self.saved_cfg = self.cfg.clone();
        self.saved_commands = self.commands.clone();
        self.synced_revision = shared::lock(&self.shared).revision;
    }

    pub(crate) fn discard_drafts(&mut self) {
        self.cfg = self.saved_cfg.clone();
        self.commands = self.saved_commands.clone();
        self.provider_idx = provider_index(&self.cfg.provider);
        self.expanded.resize(self.commands.len(), false);
        self.toast(
            "Discarded",
            "Drafts reverted to the saved state.",
            crate::shared::ToastKind::Info,
        );
    }

    pub(crate) fn toast(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        kind: crate::shared::ToastKind,
    ) {
        while self.toasts.len() >= 4 {
            self.toasts.remove(0);
        }
        self.toasts.push(ActiveToast::new(
            crate::shared::ToastMsg {
                title: title.into(),
                message: message.into(),
                kind,
            },
        ));
    }

    // -------------------------------------------------------- background work

    pub(crate) fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.model_rx {
            match rx.try_recv() {
                Ok(Ok(models)) => {
                    self.model_options = models;
                    if !self.model_options.iter().any(|m| m == &self.cfg.model)
                        && !self.cfg.model.trim().is_empty()
                    {
                        self.model_options.insert(0, self.cfg.model.clone());
                    }
                    let count = self.model_options.len();
                    self.model_state = FetchState::Loaded;
                    self.model_rx = None;
                    self.toast(
                        "Models loaded",
                        format!("Found {count} available models."),
                        crate::shared::ToastKind::Success,
                    );
                }
                Ok(Err(error)) => {
                    self.model_state = FetchState::Error(error.clone());
                    self.model_rx = None;
                    self.toast("Could not load models", error, crate::shared::ToastKind::Error);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.model_state = FetchState::Error("The model request stopped.".to_string());
                    self.model_rx = None;
                }
            }
        }

        if let Some(rx) = &self.update_rx {
            match rx.try_recv() {
                Ok(Ok(info)) => {
                    self.update_state = UpdateState::Ready(info);
                    self.update_rx = None;
                }
                Ok(Err(error)) => {
                    self.update_state = UpdateState::Error(error.clone());
                    self.update_rx = None;
                    self.toast("Update check failed", error, crate::shared::ToastKind::Error);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_state = UpdateState::Error("The update check stopped.".to_string());
                    self.update_rx = None;
                }
            }
        }

        if let Some(rx) = &self.install_rx {
            match rx.try_recv() {
                Ok(Ok(_path)) => {
                    self.update_state = UpdateState::Installed;
                    self.install_rx = None;
                    self.toast(
                        "Update ready",
                        "Flick will close and restart with the new version.",
                        crate::shared::ToastKind::Success,
                    );
                    self.request_quit();
                }
                Ok(Err(error)) => {
                    self.update_state = UpdateState::Error(error.clone());
                    self.install_rx = None;
                    self.toast("Update failed", error, crate::shared::ToastKind::Error);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_state = UpdateState::Error("The updater stopped.".to_string());
                    self.install_rx = None;
                }
            }
        }

        if let Some(rx) = &self.test_rx {
            match rx.try_recv() {
                Ok(Ok(message)) => {
                    self.test_state = TestState::Ok(message);
                    self.test_rx = None;
                }
                Ok(Err(error)) => {
                    self.test_state = TestState::Error(error);
                    self.test_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.test_state = TestState::Error("The test stopped.".to_string());
                    self.test_rx = None;
                }
            }
        }

        let busy = self.model_rx.is_some()
            || self.update_rx.is_some()
            || self.install_rx.is_some()
            || self.test_rx.is_some()
            || self.processing
            || !self.toasts.is_empty();
        if busy {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(crate) fn start_test_connection(&mut self) {
        if self.test_rx.is_some() {
            return;
        }
        let Some(key) = self
            .cfg
            .api_keys
            .iter()
            .find(|k| !k.trim().is_empty())
            .cloned()
        else {
            self.toast(
                "Add a key first",
                "Flick needs an API key to test the connection.",
                crate::shared::ToastKind::Warning,
            );
            self.test_state = TestState::Error("No key stored yet.".to_string());
            return;
        };
        if self.cfg.provider == "custom" && self.cfg.endpoint.trim().is_empty() {
            self.toast(
                "Add an endpoint first",
                "Enter the endpoint URL before testing.",
                crate::shared::ToastKind::Warning,
            );
            self.test_state = TestState::Error("Custom service needs an endpoint.".to_string());
            return;
        }
        let cfg = self.cfg.clone();
        let (tx, rx) = mpsc::channel();
        self.test_rx = Some(rx);
        self.test_state = TestState::Loading;
        std::thread::spawn(move || {
            let result = crate::api::test_connection(&cfg, &key);
            let _ = tx.send(result);
        });
    }

    pub(crate) fn start_model_fetch(&mut self) {
        if self.model_rx.is_some() {
            return;
        }
        let Some(key) = self
            .cfg
            .api_keys
            .iter()
            .find(|k| !k.trim().is_empty())
            .cloned()
        else {
            self.toast(
                "Add a key first",
                "Flick needs an API key to list this service's models.",
                crate::shared::ToastKind::Warning,
            );
            return;
        };
        if self.cfg.provider == "custom" && self.cfg.endpoint.trim().is_empty() {
            self.toast(
                "Add an endpoint first",
                "Enter the endpoint URL for the custom service.",
                crate::shared::ToastKind::Warning,
            );
            return;
        }
        let cfg = self.cfg.clone();
        let (tx, rx) = mpsc::channel();
        self.model_rx = Some(rx);
        self.model_state = FetchState::Loading;
        std::thread::spawn(move || {
            let result = crate::api::fetch_models(&cfg, &key);
            let _ = tx.send(result);
        });
    }

    pub(crate) fn start_update_check(&mut self) {
        if self.update_rx.is_some() {
            return;
        }
        if self.cfg.update_feed.trim().is_empty() {
            self.toast(
                "No update feed",
                "Add the URL of a Flick update feed first.",
                crate::shared::ToastKind::Warning,
            );
            return;
        }
        let feed = self.cfg.update_feed.clone();
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        self.update_state = UpdateState::Checking;
        std::thread::spawn(move || {
            let result = update::check(&feed, APP_VERSION);
            let _ = tx.send(result);
        });
    }

    pub(crate) fn start_install(&mut self, info: UpdateInfo) {
        if self.install_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.install_rx = Some(rx);
        self.update_state = UpdateState::Downloading;
        std::thread::spawn(move || {
            let result = update::download_and_install(&info).map(|p| p.display().to_string());
            let _ = tx.send(result);
        });
    }

    // ----------------------------------------------------------- window state

    fn handle_viewport(&mut self, ctx: &egui::Context) {
        let quit = shared::lock(&self.shared).quit;
        if ctx.input(|i| i.viewport().close_requested()) && !quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden = true;
            let mut s = shared::lock(&self.shared);
            s.show_window = false;
            s.log(
                crate::shared::LogLevel::Info,
                "Window hidden. Flick keeps running in the tray.",
            );
        }
    }

    // ------------------------------------------------------------------ chrome

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let area = ui.max_rect();

        ui.horizontal(|ui| {
            theme::logo(ui, &self.logo, 30.0);
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(theme::heading("Flick"));
                theme::faint(ui, "type, transform, done");
            });
        });
        ui.add_space(20.0);

        for page in [
            Page::Home,
            Page::Services,
            Page::Commands,
            Page::Settings,
        ] {
            let icon = match page {
                Page::Home => theme::Icon::Home,
                Page::Services => theme::Icon::Layers,
                Page::Commands => theme::Icon::Terminal,
                Page::Settings => theme::Icon::Sliders,
            };
            if theme::nav_button(ui, page.label(), icon, self.page == page).clicked() {
                self.page = page;
                self.reset_scroll = true;
            }
        }
        ui.add_space(8.0);
        theme::full_width_separator(ui);
        ui.add_space(12.0);

        let footer_height = 104.0;
        let footer_rect = egui::Rect::from_min_max(
            egui::pos2(area.left(), area.bottom() - footer_height),
            area.max,
        );
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(footer_rect).layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                let (status, color) = if self.processing {
                    ("Processing", theme::AMBER)
                } else if self.paused {
                    ("Paused", theme::AMBER)
                } else {
                    ("Listening", theme::GREEN)
                };
                theme::status_pill(ui, status, color);
                ui.add_space(10.0);
                let model = if self.cfg.model.is_empty() {
                    config::default_model_for(&self.cfg.provider)
                } else {
                    self.cfg.model.as_str()
                };
                ui.label(
                    RichText::new(theme::truncate(model, 30)).size(11.0).color(theme::FAINT),
                );
                ui.add_space(14.0);
                theme::pause_button(ui, self.paused);
            },
        );

        let quit_rect = egui::Rect::from_min_max(
            egui::pos2(area.left(), area.bottom() - 30.0),
            area.max,
        );
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(quit_rect).layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("v{APP_VERSION}")).size(10.5).color(theme::FAINT),
                    );
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Quit")
                                            .size(11.5)
                                            .color(theme::FAINT),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.request_quit();
                            }
                        },
                    );
                });
            },
        );
    }


    fn save_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Unsaved changes").size(12.0).color(theme::TEXT).strong());
            ui.label(
                RichText::new("your settings and commands are kept on this device")
                    .size(11.5)
                    .color(theme::MUTED),
            );
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if theme::primary_button(ui, "Save changes").clicked() {
                        self.save_drafts();
                    }
                    if theme::secondary_button(ui, "Discard").clicked() {
                        self.discard_drafts();
                    }
                },
            );
        });
    }



    fn show_toasts(&mut self, ctx: &egui::Context) {
        if self.toasts.is_empty() {
            return;
        }
        let mut dismiss: Option<usize> = None;
        egui::Area::new(egui::Id::new("flick_toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -18.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_max_width(370.0);
                for (index, toast) in self.toasts.iter().enumerate().rev() {
                    let color = theme::dot_color(toast.kind);
                    let response = Frame::new()
                        .fill(theme::CARD)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(11))
                        .inner_margin(Margin::symmetric(14, 11))
                        .show(ui, |ui| {
                            ui.set_max_width(330.0);
                            ui.horizontal(|ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                                ui.painter().circle_filled(rect.center(), 3.5, color);
                                ui.label(
                                    RichText::new(&toast.title)
                                        .size(12.5)
                                        .strong()
                                        .color(theme::TEXT),
                                );
                            });
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(&toast.message)
                                    .size(11.5)
                                    .color(theme::MUTED),
                            );
                        })
                        .response
                        .interact(egui::Sense::click());
                    if response.clicked() {
                        dismiss = Some(index);
                    }
                    ui.add_space(8.0);
                }
            });
        if let Some(index) = dismiss {
            self.toasts.remove(index);
        }
    }

    pub(crate) fn command_card(&mut self, ui: &mut egui::Ui, index: usize) {
        let expanded = self.expanded.get(index).copied().unwrap_or(false);
        let duplicate = self
            .commands
            .iter()
            .filter(|c| c.trigger == self.commands[index].trigger)
            .count()
            > 1;
        let mut remove = false;
        let mut toggle = false;

        theme::card().show(ui, |ui| {
            let command = &mut self.commands[index];
            ui.horizontal(|ui| {
                theme::badge(
                    ui,
                    format!("{}{}", self.cfg.prefix, command.trigger),
                    theme::AMBER,
                    theme::amber_dim(),
                );
                let (label, fg, bg) = match command.command_kind() {
                    config::CommandKind::Ai => ("AI", theme::BLUE, Color32::from_rgba_unmultiplied(106, 168, 255, 28)),
                    config::CommandKind::Local => ("Local", theme::GREEN, Color32::from_rgba_unmultiplied(74, 201, 128, 26)),
                    config::CommandKind::Shell => ("Shell", theme::MUTED, Color32::from_rgba_unmultiplied(154, 166, 181, 24)),
                };
                theme::badge(ui, label, fg, bg);
                if !command.is_valid() {
                    theme::badge(
                        ui,
                        "Empty",
                        theme::RED,
                        Color32::from_rgba_unmultiplied(244, 104, 104, 26),
                    );
                }
                if duplicate {
                    theme::badge(
                        ui,
                        "Duplicate trigger",
                        theme::AMBER,
                        Color32::from_rgba_unmultiplied(255, 201, 74, 24),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::danger_button(ui, "Remove").clicked() {
                        remove = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(if expanded { "Hide" } else { "Edit" })
                                    .size(12.0)
                                    .color(theme::MUTED),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        toggle = true;
                    }
                });
            });
            if !expanded {
                ui.add_space(3.0);
                let preview = match command.command_kind() {
                    config::CommandKind::Ai => command.prompt.clone(),
                    _ => command.value.clone(),
                };
                ui.label(
                    RichText::new(theme::truncate(&preview.replace('\n', " "), 130))
                        .size(12.0)
                        .color(theme::FAINT),
                );
            } else {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Trigger").size(11.5).color(theme::FAINT));
                    ui.add_space(4.0);
                    theme::badge(
                        ui,
                        &self.cfg.prefix,
                        theme::AMBER,
                        theme::amber_dim(),
                    );
                });
                ui.add(
                    elegance::TextInput::new(&mut command.trigger)
                        .hint("e.g. fix")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(4.0);
                let mut kind_idx = match command.command_kind() {
                    config::CommandKind::Ai => 0usize,
                    config::CommandKind::Local => 1,
                    config::CommandKind::Shell => 2,
                };
                if ui
                    .add(elegance::SegmentedControl::new(
                        &mut kind_idx,
                        ["AI command", "Local text", "Shell"],
                    ))
                    .changed()
                {
                    command.set_kind(match kind_idx {
                        0 => config::CommandKind::Ai,
                        1 => config::CommandKind::Local,
                        _ => config::CommandKind::Shell,
                    });
                }
                ui.add_space(4.0);
                match command.command_kind() {
                    config::CommandKind::Ai => {
                        ui.add(
                            elegance::TextArea::new(&mut command.prompt)
                                .label("Prompt")
                                .hint("Rewrite this text to be clearer")
                                .rows(3)
                                .desired_width(ui.available_width()),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Full system prompt")
                                .size(11.0)
                                .color(theme::FAINT),
                        );
                        Frame::new()
                            .fill(theme::INPUT_BG)
                            .stroke(Stroke::new(1.0, theme::BORDER_SOFT))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{}{}",
                                        SYSTEM_PROMPT_PREFIX, command.prompt
                                    ))
                                    .size(10.5)
                                    .monospace()
                                    .color(theme::MUTED),
                                );
                            });
                    }
                    config::CommandKind::Local => {
                        ui.add(
                            elegance::TextArea::new(&mut command.value)
                                .label("Replacement text")
                                .hint("Text inserted in place of the trigger")
                                .rows(3)
                                .desired_width(ui.available_width()),
                        );
                    }
                    config::CommandKind::Shell => {
                        ui.add(
                            elegance::TextArea::new(&mut command.value)
                                .label("Shell command")
                                .hint("Output is inserted in place of the trigger")
                                .rows(2)
                                .monospace(true)
                                .desired_width(ui.available_width()),
                        );
                    }
                }
            }
        });

        if toggle {
            self.expanded[index] = !expanded;
        }
        if remove {
            self.pending_delete = Some(index);
        }
    }

    fn add_command_modal(&mut self, ctx: &egui::Context) {
        if !self.add_open {
            return;
        }
        let mut open = true;
        let mut kind = self.add_kind;
        let mut trigger = self.add_trigger.clone();
        let mut prompt = self.add_prompt.clone();
        let mut value = self.add_value.clone();
        let mut submit = false;
        let mut cancel = false;

        elegance::Modal::new("flick_add_command", &mut open)
            .heading("Add a command")
            .subtitle("A trigger runs after any text you type in any app.")
            .header_accent(elegance::Accent::Amber)
            .max_width(560.0)
            .show(ctx, |ui| {
                ui.add(
                    elegance::SegmentedControl::new(
                        &mut kind,
                        ["AI command", "Local text"],
                    )
                    .accent(elegance::Accent::Amber),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Trigger").size(12.0).color(theme::MUTED));
                    theme::badge(ui, &self.cfg.prefix, theme::AMBER, theme::amber_dim());
                });
                ui.add(
                    elegance::TextInput::new(&mut trigger)
                        .hint("e.g. fix")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(6.0);
                if kind == 0 {
                    ui.add(
                        elegance::TextArea::new(&mut prompt)
                            .label("Prompt")
                            .hint("Rewrite this text to be clearer")
                            .rows(4)
                            .desired_width(ui.available_width()),
                    );
                } else {
                    ui.add(
                        elegance::TextArea::new(&mut value)
                            .label("Replacement text")
                            .hint("Text inserted in place of the trigger")
                            .rows(4)
                            .desired_width(ui.available_width()),
                    );
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    theme::faint(
                        ui,
                        format!(
                            "Type {} after your text to run it.",
                            theme::truncate(
                                &format!("{}{}", self.cfg.prefix, trigger),
                                20
                            )
                        ),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::primary_button(ui, "Add command").clicked() {
                            submit = true;
                        }
                        if theme::secondary_button(ui, "Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            });

        self.add_kind = kind;
        self.add_trigger = trigger;
        self.add_prompt = prompt;
        self.add_value = value;
        self.add_open = open && !cancel;
        if submit {
            let (kind_value, body_ok) = if self.add_kind == 0 {
                (config::CommandKind::Ai, !self.add_prompt.trim().is_empty())
            } else {
                (config::CommandKind::Local, !self.add_value.trim().is_empty())
            };
            let trigger = self.add_trigger.trim().to_string();
            if trigger.is_empty() || trigger.chars().count() > config::MAX_TRIGGER_CHARS {
                self.toast(
                    "Check the trigger",
                    "Use a trigger between 1 and 50 characters.",
                    crate::shared::ToastKind::Error,
                );
            } else if self.commands.iter().any(|c| c.trigger == trigger) {
                self.toast(
                    "Trigger already used",
                    format!("'{}' already exists. Pick another trigger.", trigger),
                    crate::shared::ToastKind::Error,
                );
            } else if !body_ok {
                self.toast(
                    "Add some content",
                    if self.add_kind == 0 {
                        "Write a prompt for this AI command."
                    } else {
                        "Write the text this command should insert."
                    },
                    crate::shared::ToastKind::Error,
                );
            } else {
                let command = if kind_value == config::CommandKind::Ai {
                    Command::new_ai(trigger.clone(), self.add_prompt.trim())
                } else {
                    Command::new_local(trigger.clone(), self.add_value.clone())
                };
                self.commands.push(command);
                self.expanded.push(true);
                self.add_trigger.clear();
                self.add_prompt.clear();
                self.add_value.clear();
                self.add_open = false;
                self.toast(
                    "Command added",
                    format!("Type {}{} to run it.", self.cfg.prefix, trigger),
                    crate::shared::ToastKind::Success,
                );
            }
        }
    }

    fn delete_modal(&mut self, ctx: &egui::Context) {
        let Some(index) = self.pending_delete else {
            return;
        };
        if index >= self.commands.len() {
            self.pending_delete = None;
            return;
        }
        let trigger = self.commands[index].trigger.clone();
        let mut open = true;
        let mut delete = false;
        let mut cancel = false;
        elegance::Modal::new("flick_delete_command", &mut open)
            .heading("Remove this command?")
            .subtitle(format!("{}{} will stop working.", self.cfg.prefix, trigger))
            .header_accent(elegance::Accent::Red)
            .max_width(460.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    theme::muted(ui, "This only removes the command; your other settings stay.");
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::danger_button(ui, "Remove command").clicked() {
                            delete = true;
                        }
                        if theme::secondary_button(ui, "Keep it").clicked() {
                            cancel = true;
                        }
                    });
                });
            });
        if delete {
            self.commands.remove(index);
            if index < self.expanded.len() {
                self.expanded.remove(index);
            }
            self.pending_delete = None;
            self.toast(
                "Command removed",
                format!("{}{} is no longer active.", self.cfg.prefix, trigger),
                crate::shared::ToastKind::Info,
            );
        } else if cancel || !open {
            self.pending_delete = None;
        }
    }

    fn show_modals(&mut self, ctx: &egui::Context) {
        self.add_command_modal(ctx);
        self.delete_modal(ctx);
    }
}

impl eframe::App for FlickApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (show, quit) = {
            let mut s = shared::lock(&self.shared);
            let show = s.show_window;
            s.show_window = false;
            (show, s.quit)
        };
        if quit && !self.closing {
            self.closing = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if show && !quit {
            if self.hidden {
                self.hidden = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.sync();
        self.poll_background(&ctx);
        self.handle_viewport(&ctx);

        let root = ui.max_rect();
        ui.painter().rect_filled(root, 0, theme::BG);

        let sidebar_rect = egui::Rect::from_min_max(
            egui::pos2(root.left(), root.top()),
            egui::pos2(root.left() + theme::SIDEBAR_W, root.top() + root.height()),
        );
        ui.painter().rect_filled(sidebar_rect, 0, theme::SIDEBAR);
        ui.painter().vline(
            sidebar_rect.right(),
            sidebar_rect.y_range(),
            egui::Stroke::new(1.0, theme::BORDER_SOFT),
        );

        let content_max = egui::Rect::from_min_max(
            egui::pos2(sidebar_rect.right(), root.top()),
            root.max,
        );
        let content_inner = content_max.shrink2(egui::vec2(
            theme::CONTENT_PAD_X,
            theme::CONTENT_PAD_Y,
        ));

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(content_inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if self.reset_scroll {
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                self.reset_scroll = false;
                scroll.show(ui, |ui| {
                    match self.page {
                        Page::Home => self.show_home(ui),
                        Page::Services => self.show_services(ui),
                        Page::Commands => self.show_commands(ui),
                        Page::Settings => self.show_settings(ui),
                    }
                    ui.add_space(20.0);
                });
            },
        );

        if self.is_dirty() {
            let save_rect = egui::Rect::from_min_max(
                egui::pos2(content_max.left(), content_max.bottom() - 46.0),
                content_max.max,
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(save_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    self.save_bar(ui);
                },
            );
        }

        self.show_toasts(&ctx);
        self.show_modals(&ctx);

        if self.processing {
            ctx.request_repaint_after(Duration::from_millis(140));
        }
    }


    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let mut s = shared::lock(&self.shared);
        s.quit = true;
    }
}

// ------------------------------------------------------------------ helpers

pub(crate) fn provider_index(provider: &str) -> usize {
    match provider {
        "groq" => 1,
        "custom" => 2,
        _ => 0,
    }
}

pub(crate) fn provider_name(index: usize) -> &'static str {
    match index {
        1 => "groq",
        2 => "custom",
        _ => "gemini",
    }
}

pub(crate) fn spinner_index(spinner: &str) -> usize {
    match spinner {
        "static" => 1,
        "off" => 2,
        _ => 0,
    }
}

pub(crate) fn spinner_name(index: usize) -> &'static str {
    match index {
        1 => "static",
        2 => "off",
        _ => "animated",
    }
}

pub(crate) fn top_commands_for(days: &[(LocalDate, std::collections::BTreeMap<String, u64>)]) -> Vec<String> {
    days.iter()
        .flat_map(|(_, counts)| counts.iter())
        .fold(std::collections::BTreeMap::<String, u64>::new(), |mut acc, (name, count)| {
            *acc.entry(name.clone()).or_insert(0) += count;
            acc
        })
        .into_iter()
        .collect::<Vec<_>>()
        .into_iter()
        .sorted_by_count()
        .into_iter()
        .map(|(name, _)| name)
        .take(6)
        .collect()
}

trait SortedByCount: Iterator<Item = (String, u64)> + Sized {
    fn sorted_by_count(self) -> Vec<(String, u64)>;
}

impl<I: Iterator<Item = (String, u64)>> SortedByCount for I {
    fn sorted_by_count(self) -> Vec<(String, u64)> {
        let mut rows: Vec<(String, u64)> = self.collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        rows
    }
}

fn load_logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let image = image::load_from_memory(include_bytes!("../assets/flick-logo.png"))
        .map(|img| img.to_rgba8())
        .ok();
    let color_image = match image {
        Some(image) => egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ),
        None => egui::ColorImage::filled([1, 1], Color32::TRANSPARENT),
    };
    ctx.load_texture("flick_logo", color_image, egui::TextureOptions::LINEAR)
}
