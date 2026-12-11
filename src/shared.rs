//! State shared by the UI thread, the keyboard engine, and worker threads.

use crate::analytics::Analytics;
use crate::config::{self, Command, Config};
use crate::date::{LocalDate, now_clock};
use crate::reply::ComposerSession;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

pub const MAX_LOG_LINES: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Success,
    Warn,
    Error,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub time: String,
    pub level: LogLevel,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct ToastMsg {
    pub title: String,
    pub message: String,
    pub kind: ToastKind,
}

pub struct Shared {
    pub config: Config,
    pub commands: Vec<Command>,
    pub analytics: Analytics,
    pub processing: bool,
    pub paused: bool,
    /// Bumped whenever config or commands change, from the UI or the watcher.
    pub revision: u64,
    /// Bumped whenever analytics change.
    pub analytics_revision: u64,
    pub logs: VecDeque<LogLine>,
    pub log_revision: u64,
    pub toasts: VecDeque<ToastMsg>,
    pub show_window: bool,
    pub composer_request: Option<ComposerSession>,
    pub quit: bool,
}

impl Shared {
    pub fn load(_paths: &config::Paths) -> Result<Self, String> {
        for note in config::migrate_if_needed() {
            let _ = note;
        }
        let mut config = Config::load().unwrap_or_default();
        if !config.api_keys.is_empty() {
            let plaintext_keys = config.api_keys.clone();
            match crate::secrets::save_provider_keys(&config.provider, &plaintext_keys) {
                Ok(()) => {
                    config.api_keys.clear();
                    let _ = config.save();
                    config.api_keys = plaintext_keys;
                }
                Err(error) => {
                    return Err(format!(
                        "Flick found a legacy plaintext API key but could not move it to the OS credential store: {error}. The original config was left unchanged."
                    ));
                }
            }
        } else {
            config.api_keys =
                crate::secrets::load_provider_keys(&config.provider).unwrap_or_default();
        }
        let (commands, warnings) = config::load_commands();
        let analytics = Analytics::load();
        let mut shared = Self::new(config, commands, analytics);
        for warning in warnings {
            shared.log(LogLevel::Warn, warning);
        }
        Ok(shared)
    }

    pub fn save(&self) -> Result<(), String> {
        self.config.save()?;
        config::save_commands(&self.commands)?;
        self.analytics.save()?;
        Ok(())
    }

    pub fn new(config: Config, commands: Vec<Command>, analytics: Analytics) -> Self {
        let mut analytics = analytics;
        analytics.prune(LocalDate::today());
        Self {
            config: config.normalized(),
            commands,
            analytics,
            processing: false,
            paused: false,
            revision: 1,
            analytics_revision: 1,
            logs: VecDeque::new(),
            log_revision: 1,
            toasts: VecDeque::new(),
            show_window: false,
            composer_request: None,
            quit: false,
        }
    }

    pub fn request_repaint(&self) {}

    pub fn log(&mut self, level: LogLevel, text: impl Into<String>) {
        let text = text.into();
        let prefix = match level {
            LogLevel::Info => "INFO",
            LogLevel::Success => " OK ",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERR ",
        };
        let line = format!("[{}] [{}] {}", now_clock(), prefix, text);
        config::append_log(&line);
        self.logs.push_back(LogLine {
            time: now_clock(),
            level,
            text,
        });
        while self.logs.len() > MAX_LOG_LINES {
            self.logs.pop_front();
        }
        self.log_revision = self.log_revision.wrapping_add(1);
        self.request_repaint();
    }

    pub fn toast(&mut self, title: impl Into<String>, message: impl Into<String>, kind: ToastKind) {
        self.toasts.push_back(ToastMsg {
            title: title.into(),
            message: message.into(),
            kind,
        });
        while self.toasts.len() > 5 {
            self.toasts.pop_front();
        }
        self.request_repaint();
    }

    pub fn notify(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        kind: ToastKind,
    ) {
        let title = title.into();
        let message = message.into();
        let level = match kind {
            ToastKind::Info => LogLevel::Info,
            ToastKind::Success => LogLevel::Success,
            ToastKind::Warning => LogLevel::Warn,
            ToastKind::Error => LogLevel::Error,
        };
        self.log(level, message.clone());
        self.toast(title, message, kind);
    }

    pub fn set_processing(&mut self, value: bool) {
        self.processing = value;
        self.request_repaint();
    }

    pub fn record_command(&mut self, trigger: &str) {
        self.analytics.record(trigger, LocalDate::today());
        if let Err(e) = self.analytics.save() {
            self.log(LogLevel::Warn, format!("Could not save analytics: {e}"));
        }
        self.analytics_revision = self.analytics_revision.wrapping_add(1);
        self.request_repaint();
    }

    pub fn apply_config(&mut self, cfg: Config) {
        self.config = cfg.normalized();
        self.revision = self.revision.wrapping_add(1);
        self.request_repaint();
    }

    pub fn apply_commands(&mut self, commands: Vec<Command>) {
        self.commands = commands;
        self.revision = self.revision.wrapping_add(1);
        self.request_repaint();
    }

    pub fn reload_from_disk(&mut self) -> Result<(), String> {
        let cfg = Config::load()?;
        let (commands, warnings) = config::load_commands();
        self.apply_config(cfg);
        self.apply_commands(commands);
        for warning in warnings {
            self.log(LogLevel::Warn, warning);
        }
        self.log(LogLevel::Info, "Reloaded config and commands from disk.");
        Ok(())
    }
}

pub fn lock(shared: &Arc<Mutex<Shared>>) -> MutexGuard<'_, Shared> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// UI-side toast with a lifetime.
#[derive(Clone, Debug)]
pub struct ActiveToast {
    pub title: String,
    pub message: String,
    pub kind: ToastKind,
    pub created: Instant,
}

impl ActiveToast {
    pub fn new(msg: ToastMsg) -> Self {
        Self {
            title: msg.title,
            message: msg.message,
            kind: msg.kind,
            created: Instant::now(),
        }
    }

    pub fn expired(&self) -> bool {
        self.created.elapsed().as_secs_f32() > 5.0
    }

    pub fn remaining(&self) -> f32 {
        (1.0 - self.created.elapsed().as_secs_f32() / 5.0).clamp(0.0, 1.0)
    }
}
