#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! Flick — native cross-platform text transformer with a Slint UI.
//! The engine owns the platform input hook, tray integration and hot reload;
//! this thread only renders and dispatches user intent.

mod actions;
mod active_target;
mod analytics;
mod api;
mod config;
mod date;
#[cfg(windows)]
mod engine;
#[cfg(not(windows))]
#[path = "engine_portable.rs"]
mod engine;
mod providers;
mod reply;
mod secrets;
mod shared;
mod shortcuts;
mod smart_context;
mod update;
#[cfg(windows)]
mod win;
#[cfg(not(windows))]
#[path = "win_portable.rs"]
mod win;

use std::sync::{Arc, Mutex};

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::analytics::Analytics;
use crate::config::{Command, CommandKind, Config};
use crate::date::LocalDate;
use crate::engine::EngineHandle;
use crate::shared::{LogLevel, Shared};
use crate::update as updater;

slint::include_modules!();

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

fn rgb(r: u8, g: u8, b: u8) -> slint::Color {
    slint::Color::from_rgb_u8(r, g, b)
}

fn amber() -> slint::Color {
    rgb(255, 201, 74)
}

fn green() -> slint::Color {
    rgb(74, 201, 128)
}

fn red() -> slint::Color {
    rgb(255, 137, 137)
}

fn faint() -> slint::Color {
    rgb(158, 158, 166)
}

// ---------------------------------------------------------------- state

pub struct AppState {
    pub shared: Arc<Mutex<Shared>>,
    pub engine: EngineHandle,
    pub cfg: Mutex<Config>,
    pub commands: Mutex<Vec<Command>>,
    pub analytics: Mutex<Analytics>,
    pub paused: Mutex<bool>,
    pub search: Mutex<String>,
    pub new_key: Mutex<String>,
    pub add_kind: Mutex<i32>,
    pub add_trigger: Mutex<String>,
    pub add_prompt: Mutex<String>,
    pub add_value: Mutex<String>,
    pub expanded: Mutex<Vec<bool>>,
}

impl AppState {
    fn new() -> Result<Self, String> {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
                windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            );
        }

        let paths = config::ensure_data_dir()?;
        let shared = Arc::new(Mutex::new(Shared::load(&paths)?));
        let engine = engine::start(Arc::clone(&shared));

        let s = shared.lock().unwrap();
        let cfg = s.config.clone();
        let commands = s.commands.clone();
        let analytics = s.analytics.clone();
        let paused = s.paused;
        drop(s);

        Ok(Self {
            shared,
            engine,
            cfg: Mutex::new(cfg),
            commands: Mutex::new(commands),
            analytics: Mutex::new(analytics),
            paused: Mutex::new(paused),
            search: Mutex::new(String::new()),
            new_key: Mutex::new(String::new()),
            add_kind: Mutex::new(0),
            add_trigger: Mutex::new(String::new()),
            add_prompt: Mutex::new(String::new()),
            add_value: Mutex::new(String::new()),
            expanded: Mutex::new(vec![false; 0]),
        })
    }

    fn sync_expanded(&self, len: usize) {
        let mut expanded = self.expanded.lock().unwrap();
        expanded.resize(len, false);
    }

    fn set_paused(&self, paused: bool) {
        *self.paused.lock().unwrap() = paused;
        let mut s = self.shared.lock().unwrap();
        s.paused = paused;
        s.log(
            LogLevel::Info,
            if paused {
                "Triggers paused."
            } else {
                "Triggers resumed."
            },
        );
    }

    fn save_drafts(&self) {
        let mut s = self.shared.lock().unwrap();
        let cfg = self.cfg.lock().unwrap().clone();
        if let Err(error) = secrets::save_provider_keys(&cfg.provider, &cfg.api_keys) {
            s.log(LogLevel::Error, error);
        }
        s.config = cfg;
        s.commands = self.commands.lock().unwrap().clone();
        let _ = s.save();
        if let Ok(analytics) = self.analytics.lock() {
            let _ = analytics.save();
        }
    }
}

// ---------------------------------------------------------------- helpers

fn truncate(text: &str, max: usize) -> SharedString {
    if text.chars().count() <= max {
        return SharedString::from(text);
    }
    let cut = text
        .char_indices()
        .nth(max.saturating_sub(1))
        .map(|(i, _)| i)
        .unwrap_or(0);
    SharedString::from(format!("{}…", &text[..cut]))
}

fn format_count(v: u64) -> SharedString {
    let d = v.to_string();
    let mut out = String::new();
    for (i, ch) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    SharedString::from(out)
}

fn mask_key(key: &str) -> SharedString {
    let key = key.trim();
    let count = key.chars().count();
    if count <= 8 {
        return SharedString::from("••••••");
    }
    let head: String = key.chars().take(4).collect();
    let tail: String = key.chars().skip(count - 4).collect();
    SharedString::from(format!("{head}••••{tail}"))
}

fn toast(ui: &MainWindow, kind: i32, title: &str, body: &str) {
    ui.set_toast_title(title.into());
    ui.set_toast_body(body.into());
    ui.set_toast_kind(kind);
    ui.set_toast_visible(true);

    let weak = ui.as_weak();
    let title = title.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(3600));
        if let Some(ui) = weak.upgrade() {
            if ui.get_toast_title().as_str() == title {
                ui.set_toast_visible(false);
            }
        }
    });
}

fn start_reply_generation(
    ui: slint::Weak<ReplyComposer>,
    state: Arc<Mutex<AppState>>,
    session: Arc<Mutex<reply::ComposerSession>>,
    instruction: String,
    current_draft: Option<String>,
) {
    let Some(window) = ui.upgrade() else { return };
    window.set_generating(true);
    window.set_status_error(false);
    window.set_status_message("Contacting provider…".into());
    drop(window);

    let cfg = state.lock().unwrap().cfg.lock().unwrap().clone();
    let context = session.lock().unwrap().context.clone();
    std::thread::spawn(move || {
        let result = reply::generate(&cfg, &context, &instruction, current_draft.as_deref());
        let _ = slint::invoke_from_event_loop(move || {
            let Some(window) = ui.upgrade() else { return };
            window.set_generating(false);
            match result {
                Ok(draft) => {
                    window.set_draft_text(draft.into());
                    window.set_status_error(false);
                    window.set_status_message("Reply ready".into());
                }
                Err(error) => {
                    window.set_status_error(true);
                    window.set_status_message(truncate(&error, 34));
                }
            }
        });
    });
}

// ---------------------------------------------------------------- refreshers

fn refresh_home(state: &AppState, ui: &MainWindow) {
    let today = LocalDate::today();
    let analytics = state.analytics.lock().unwrap();
    let days = analytics.last_days(today, 7);
    let week_total = analytics.total_in(&days);
    let month_total = analytics.month_total(today);
    let top = analytics.top_this_month(today);
    let prefix = state.cfg.lock().unwrap().prefix.clone();

    let max = days
        .iter()
        .map(|(_, m)| m.values().sum::<u64>())
        .max()
        .unwrap_or(0)
        .max(1);

    let bars: Vec<WeekBar> = days
        .iter()
        .map(|(day, counts)| {
            let count: u64 = counts.values().sum();
            let ratio = count as f32 / max as f32;
            WeekBar {
                day: day.weekday_short().into(),
                value: format_count(count),
                h: 6.0 + ratio * 76.0,
                today: *day == today,
            }
        })
        .collect();

    let (top_name, top_count) = match &top {
        Some((name, count)) => (format!("{prefix}{name}"), format_count(*count)),
        None => ("Nothing yet".to_string(), format_count(0)),
    };

    let week_commands = analytics.commands_in(&days);
    let week_max = week_commands
        .first()
        .map(|(_, count)| *count)
        .unwrap_or(0)
        .max(1);
    let top_rows: Vec<TopCommand> = week_commands
        .iter()
        .take(3)
        .enumerate()
        .map(|(i, (name, count))| TopCommand {
            rank: format!("{:02}", i + 1).into(),
            name: format!("{prefix}{name}").into(),
            count: format_count(*count),
            w: 2.0 + (*count as f32 / week_max as f32) * 172.0,
        })
        .collect();

    let (has_recent, last_command, last_meta) = match analytics.last_used() {
        Some((day, command, count)) => {
            let when = if day == today {
                "today".to_string()
            } else {
                format!("{} {}", day.month_short(), day.day)
            };
            (
                true,
                format!("{prefix}{command}"),
                format!(
                    "{} run{} · {}",
                    count,
                    if count == 1 { "" } else { "s" },
                    when
                ),
            )
        }
        None => (false, String::new(), String::new()),
    };

    let run_word = if top_count == "1" { " run" } else { " runs" };
    ui.set_month_label(today.month_label().into());
    ui.set_month_total(format_count(month_total));
    ui.set_month_top((top_name).into());
    ui.set_month_top_count((top_count.clone() + run_word).into());
    ui.set_week_total(format_count(week_total));
    ui.set_week(ModelRc::new(VecModel::from(bars)));
    ui.set_top_commands(ModelRc::new(VecModel::from(top_rows)));
    ui.set_has_recent(has_recent);
    ui.set_last_command(last_command.into());
    ui.set_last_meta(last_meta.into());
}

fn refresh_services(state: &AppState, ui: &MainWindow) {
    let cfg = state.cfg.lock().unwrap();
    let provider = providers::by_id(&cfg.provider);
    let index = providers::all()
        .iter()
        .position(|p| p.id == cfg.provider)
        .unwrap_or(0) as i32;

    let keys: Vec<KeyRow> = cfg
        .api_keys
        .iter()
        .enumerate()
        .filter(|(_, key)| !key.trim().is_empty())
        .map(|(idx, key)| KeyRow {
            idx: idx as i32,
            masked: mask_key(key),
        })
        .collect();

    ui.set_provider_index(index);
    ui.set_provider_note(provider.map(|p| p.note).unwrap_or("").into());
    ui.set_needs_endpoint(
        provider
            .map(|p| providers::needs_endpoint(p.id))
            .unwrap_or(false),
    );
    ui.set_model(cfg.model.clone().into());
    ui.set_endpoint(cfg.endpoint.clone().into());
    ui.set_key_count(keys.len() as i32);
    ui.set_key_count_label(
        format!(
            "{} key{}",
            keys.len(),
            if keys.len() == 1 { "" } else { "s" }
        )
        .into(),
    );
    ui.set_keys(ModelRc::new(VecModel::from(keys)));
}

fn refresh_commands(state: &AppState, ui: &MainWindow) {
    let prefix = state.cfg.lock().unwrap().prefix.clone();
    let query = state.search.lock().unwrap().to_lowercase();
    let commands = state.commands.lock().unwrap();
    let expanded = state.expanded.lock().unwrap();

    let mut rows: Vec<CommandItem> = Vec::new();
    for (idx, command) in commands.iter().enumerate() {
        let hay = format!(
            "{}{}{}",
            command.trigger.to_lowercase(),
            command.prompt.to_lowercase(),
            command.value.to_lowercase()
        );
        if !query.is_empty() && !hay.contains(&query) {
            continue;
        }
        let kind = match command.command_kind() {
            CommandKind::Ai => "AI",
            CommandKind::Local => "Local",
            CommandKind::Shell => "Shell",
        };
        let detail = if command.command_kind() == CommandKind::Ai {
            command.prompt.clone()
        } else {
            command.value.clone()
        };
        let detail_label = match command.command_kind() {
            CommandKind::Ai => "PROMPT",
            CommandKind::Local => "REPLACEMENT",
            CommandKind::Shell => "SHELL COMMAND",
        };
        rows.push(CommandItem {
            idx: idx as i32,
            trigger: format!("{prefix}{}", command.trigger).into(),
            kind: kind.into(),
            preview: truncate(&detail.replace('\n', " "), 140),
            detail: truncate(&detail, 360),
            detail_label: detail_label.into(),
            expanded: *expanded.get(idx).unwrap_or(&false),
        });
    }

    ui.set_command_count(rows.len() as i32);
    ui.set_commands(ModelRc::new(VecModel::from(rows)));
}

fn refresh_settings(state: &AppState, ui: &MainWindow) {
    let cfg = state.cfg.lock().unwrap();
    ui.set_prefix(cfg.prefix.clone().into());
    ui.set_temperature(cfg.temperature);
    ui.set_temperature_label(format!("{:.2}", cfg.temperature).into());
    ui.set_key_delay(cfg.key_delay as f32);
    ui.set_key_delay_label(format!("{} ms", cfg.key_delay).into());
    ui.set_composer_shortcut(cfg.composer_shortcut.clone().into());
}

fn refresh_chrome(state: &AppState, ui: &MainWindow) {
    let paused = *state.paused.lock().unwrap();
    ui.set_paused(paused);
    if paused {
        ui.set_paused_bg(green());
        ui.set_paused_fg(rgb(7, 24, 15));
        ui.set_paused_label("Resume triggers".into());
        ui.set_env_label("Paused".into());
        ui.set_env_color(amber());
    } else {
        ui.set_paused_bg(amber());
        ui.set_paused_fg(rgb(26, 20, 5));
        ui.set_paused_label("Pause triggers".into());
        ui.set_env_label("Listening".into());
        ui.set_env_color(green());
    }
}

fn refresh_all(state: &AppState, ui: &MainWindow) {
    refresh_home(state, ui);
    refresh_services(state, ui);
    refresh_commands(state, ui);
    refresh_settings(state, ui);
    refresh_chrome(state, ui);
}

// ---------------------------------------------------------------- entry

fn main() {
    if let Err(err) = run() {
        eprintln!("Flick could not start: {err}");
    }
}

fn run() -> Result<(), slint::PlatformError> {
    let state = Arc::new(Mutex::new(
        AppState::new().map_err(slint::PlatformError::Other)?,
    ));

    let ui = MainWindow::new()?;
    let reply_ui = ReplyComposer::new()?;
    let reply_session = Arc::new(Mutex::new(reply::ComposerSession::default()));

    ui.set_version(APP_VERSION.into());
    ui.set_page("Commands".into());
    ui.set_test_status("Not tested yet.".into());
    ui.set_test_color(faint());
    ui.set_update_status("Not checked yet.".into());
    ui.set_update_color(faint());
    ui.set_toast_visible(false);

    // ---- reply composer
    reply_ui.on_select_tone({
        let weak = reply_ui.as_weak();
        let state = Arc::clone(&state);
        let session = Arc::clone(&reply_session);
        move |tone| {
            if tone == 5 {
                if let Some(window) = weak.upgrade() {
                    window.set_status_error(false);
                    window.set_status_message("Describe the custom tone".into());
                }
                return;
            }
            match reply::tone_instruction(tone, "") {
                Ok(instruction) => start_reply_generation(
                    weak.clone(),
                    Arc::clone(&state),
                    Arc::clone(&session),
                    instruction.to_string(),
                    None,
                ),
                Err(error) => {
                    if let Some(window) = weak.upgrade() {
                        window.set_status_error(true);
                        window.set_status_message(truncate(&error, 34));
                    }
                }
            }
        }
    });

    reply_ui.on_custom_prompt_submitted({
        let weak = reply_ui.as_weak();
        let state = Arc::clone(&state);
        let session = Arc::clone(&reply_session);
        move |custom: SharedString| match reply::tone_instruction(5, custom.as_str()) {
            Ok(instruction) => start_reply_generation(
                weak.clone(),
                Arc::clone(&state),
                Arc::clone(&session),
                instruction.to_string(),
                None,
            ),
            Err(error) => {
                if let Some(window) = weak.upgrade() {
                    window.set_status_error(true);
                    window.set_status_message(truncate(&error, 34));
                }
            }
        }
    });

    reply_ui.on_refine({
        let weak = reply_ui.as_weak();
        let state = Arc::clone(&state);
        let session = Arc::clone(&reply_session);
        move |command: SharedString| {
            let Some(window) = weak.upgrade() else { return };
            let draft = window.get_draft_text().to_string();
            drop(window);
            match reply::refinement_instruction(command.as_str()) {
                Ok(instruction) => start_reply_generation(
                    weak.clone(),
                    Arc::clone(&state),
                    Arc::clone(&session),
                    instruction.to_string(),
                    Some(draft),
                ),
                Err(error) => {
                    if let Some(window) = weak.upgrade() {
                        window.set_status_error(true);
                        window.set_status_message(truncate(&error, 34));
                    }
                }
            }
        }
    });

    reply_ui.on_copy_clicked({
        let weak = reply_ui.as_weak();
        let state = Arc::clone(&state);
        move || {
            let Some(window) = weak.upgrade() else { return };
            let draft = window.get_draft_text().to_string();
            let engine_id = state.lock().unwrap().engine.hwnd();
            match reply::copy(&draft, engine_id, win::register_clipboard_formats()) {
                Ok(()) => {
                    window.set_status_error(false);
                    window.set_status_message("Copied".into());
                }
                Err(error) => {
                    window.set_status_error(true);
                    window.set_status_message(truncate(&error, 34));
                }
            }
        }
    });

    reply_ui.on_insert_clicked({
        let weak = reply_ui.as_weak();
        let state = Arc::clone(&state);
        let session = Arc::clone(&reply_session);
        move || {
            let Some(window) = weak.upgrade() else { return };
            let draft = window.get_draft_text().to_string();
            let session = session.lock().unwrap().clone();
            let engine_id = state.lock().unwrap().engine.hwnd();
            if draft.trim().is_empty() {
                window.set_status_error(true);
                window.set_status_message("Nothing to insert".into());
                return;
            }
            let _ = window.hide();
            let weak = weak.clone();
            std::thread::spawn(move || {
                let result = reply::insert(
                    &draft,
                    &session,
                    engine_id,
                    win::register_clipboard_formats(),
                );
                if let Err(error) = result {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            window.set_status_error(true);
                            window.set_status_message(truncate(&error, 34));
                            let _ = window.show();
                        }
                    });
                }
            });
        }
    });

    reply_ui.on_close_clicked({
        let weak = reply_ui.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                let _ = window.hide();
            }
        }
    });

    ui.on_preview_reply({
        let state = Arc::clone(&state);
        move || {
            state
                .lock()
                .unwrap()
                .shared
                .lock()
                .unwrap()
                .composer_request = Some(reply::ComposerSession {
                context: "Can you send the updated notes today?".into(),
                target: None,
                error: None,
            });
        }
    });

    let composer_timer = slint::Timer::default();
    composer_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(50),
        {
            let weak = reply_ui.as_weak();
            let state = Arc::clone(&state);
            let session = Arc::clone(&reply_session);
            move || {
                let request = state
                    .lock()
                    .unwrap()
                    .shared
                    .lock()
                    .unwrap()
                    .composer_request
                    .take();
                let Some(request) = request else { return };
                *session.lock().unwrap() = request.clone();
                let Some(window) = weak.upgrade() else { return };
                let context_preview = request.error.clone().unwrap_or_else(|| request.preview());
                window.set_context_preview(context_preview.into());
                window.set_draft_text("".into());
                window.set_custom_prompt("".into());
                window.set_custom_tone(false);
                window.set_selected_tone(0);
                window.set_generating(false);
                window.set_status_error(request.error.is_some());
                window.set_status_message(
                    request
                        .error
                        .as_deref()
                        .map(|_| "Context unavailable")
                        .unwrap_or("")
                        .into(),
                );
                let _ = window.show();
            }
        },
    );

    // ---- providers catalog
    {
        let labels: Vec<SharedString> = providers::all().iter().map(|p| p.label.into()).collect();
        ui.set_providers(ModelRc::new(VecModel::from(labels)));
    }

    // ---- navigation
    ui.on_navigate({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move |page_name: SharedString| {
            if let Some(ui) = ui_weak.upgrade() {
                *state.lock().unwrap().search.lock().unwrap() = String::new();
                ui.set_page(page_name);
                ui.set_search("".into());
                ui.set_toast_visible(false);
                ui.window().request_redraw();
            }
        }
    });

    // ---- save
    ui.on_save({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move || {
            state.lock().unwrap().save_drafts();
            if let Some(ui) = ui_weak.upgrade() {
                toast(
                    &ui,
                    1,
                    "Saved",
                    "Your settings and commands are stored on this device.",
                );
            }
        }
    });

    // ---- pause / resume
    ui.on_toggle_paused({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move || {
            let paused = *state.lock().unwrap().paused.lock().unwrap();
            state.lock().unwrap().set_paused(!paused);
            if let Some(ui) = ui_weak.upgrade() {
                refresh_chrome(&state.lock().unwrap(), &ui);
            }
        }
    });

    // ---- quit
    ui.on_quit({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move || {
            state.lock().unwrap().engine.quit();
            state.lock().unwrap().save_drafts();
            if let Some(ui) = ui_weak.upgrade() {
                let _ = ui.hide();
            }
            slint::quit_event_loop().ok();
        }
    });

    // ---- minimize (yellow traffic light)
    ui.on_minimize(|| {
        win::minimize_main_window("Flick");
    });

    // ---- provider selection
    ui.on_provider_selected({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move |label: SharedString| {
            let label = label.to_string();
            let Some(provider) = providers::all().iter().find(|p| p.label == label) else {
                return;
            };
            {
                let mut s = state.lock().unwrap();
                let mut cfg = s.cfg.lock().unwrap();
                cfg.provider = provider.id.to_string();
                cfg.model = provider.default_model.to_string();
                cfg.api_keys = secrets::load_provider_keys(provider.id).unwrap_or_default();
                if !providers::needs_endpoint(provider.id) {
                    cfg.endpoint.clear();
                }
            }
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_has_models(false);
                ui.set_models(ModelRc::new(VecModel::from(Vec::<SharedString>::new())));
                ui.set_test_status("Not tested yet.".into());
                ui.set_test_color(faint());
                refresh_services(&state.lock().unwrap(), &ui);
            }
        }
    });

    ui.on_model_changed({
        let state = Arc::clone(&state);
        move |value: SharedString| {
            state.lock().unwrap().cfg.lock().unwrap().model = value.to_string();
        }
    });

    ui.on_endpoint_changed({
        let state = Arc::clone(&state);
        move |value: SharedString| {
            state.lock().unwrap().cfg.lock().unwrap().endpoint = value.to_string();
        }
    });

    // ---- fetch the provider's model catalog
    ui.on_fetch_models({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move || {
            let (cfg, key) = {
                let s = state.lock().unwrap();
                let cfg = s.cfg.lock().unwrap().clone();
                let key = cfg
                    .api_keys
                    .iter()
                    .find(|k| !k.trim().is_empty())
                    .cloned()
                    .unwrap_or_default();
                (cfg, key)
            };
            let Some(ui) = ui_weak.upgrade() else { return };
            if key.trim().is_empty() {
                toast(
                    &ui,
                    2,
                    "Add a key first",
                    "Flick needs an API key to list models.",
                );
                return;
            }
            ui.set_test_status("Loading models…".into());
            ui.set_test_color(amber());
            let ui_weak = ui.as_weak();
            std::thread::spawn(move || {
                let result = api::fetch_models(&cfg, &key);
                let Some(ui) = ui_weak.upgrade() else { return };
                match result {
                    Ok(list) if !list.is_empty() => {
                        let models: Vec<SharedString> =
                            list.into_iter().map(SharedString::from).collect();
                        ui.set_models(ModelRc::new(VecModel::from(models)));
                        ui.set_has_models(true);
                        ui.set_test_status("Models loaded.".into());
                        ui.set_test_color(green());
                    }
                    Ok(_) => {
                        ui.set_test_status("No models were returned.".into());
                        ui.set_test_color(red());
                    }
                    Err(err) => {
                        ui.set_test_status(truncate(&err, 90));
                        ui.set_test_color(red());
                    }
                }
            });
        }
    });

    ui.on_key_changed({
        let state = Arc::clone(&state);
        move |value: SharedString| {
            *state.lock().unwrap().new_key.lock().unwrap() = value.to_string();
        }
    });

    // ---- add key
    ui.on_add_key({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move || {
            let key = state
                .lock()
                .unwrap()
                .new_key
                .lock()
                .unwrap()
                .trim()
                .to_string();
            let Some(ui) = ui_weak.upgrade() else { return };
            if key.is_empty() {
                toast(&ui, 2, "Empty key", "Paste an API key first.");
                return;
            }
            {
                let s = state.lock().unwrap();
                let mut cfg = s.cfg.lock().unwrap();
                if cfg.api_keys.iter().any(|k| k == &key) {
                    drop(cfg);
                    toast(&ui, 2, "Already added", "That key is already in the list.");
                    return;
                }
                cfg.api_keys.push(key);
            }
            state.lock().unwrap().new_key.lock().unwrap().clear();
            ui.set_key_draft("".into());
            refresh_services(&state.lock().unwrap(), &ui);
            toast(&ui, 1, "Key added", "Save changes to apply it.");
        }
    });

    // ---- remove key
    ui.on_remove_key({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move |index: i32| {
            {
                let s = state.lock().unwrap();
                let mut cfg = s.cfg.lock().unwrap();
                let idx = index.max(0) as usize;
                if idx < cfg.api_keys.len() {
                    cfg.api_keys.remove(idx);
                }
            }
            if let Some(ui) = ui_weak.upgrade() {
                refresh_services(&state.lock().unwrap(), &ui);
                toast(&ui, 1, "Key removed", "Save changes to apply it.");
            }
        }
    });

    // ---- test connection
    ui.on_test_connection({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move || {
            let (cfg, key) = {
                let s = state.lock().unwrap();
                let cfg = s.cfg.lock().unwrap().clone();
                let key = cfg
                    .api_keys
                    .iter()
                    .find(|k| !k.trim().is_empty())
                    .cloned()
                    .unwrap_or_default();
                (cfg, key)
            };
            let Some(ui) = ui_weak.upgrade() else { return };
            if key.is_empty() {
                ui.set_test_status("Add an API key first.".into());
                ui.set_test_color(red());
                return;
            }
            ui.set_test_status("Testing…".into());
            ui.set_test_color(amber());
            let ui_weak = ui.as_weak();
            std::thread::spawn(move || {
                let result = api::test_connection(&cfg, &key);
                let Some(ui) = ui_weak.upgrade() else { return };
                match result {
                    Ok(message) => {
                        ui.set_test_status(truncate(&message, 110));
                        ui.set_test_color(green());
                    }
                    Err(err) => {
                        ui.set_test_status(truncate(&err, 110));
                        ui.set_test_color(red());
                    }
                }
            });
        }
    });

    // ---- command search
    ui.on_search_changed({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move |query: SharedString| {
            *state.lock().unwrap().search.lock().unwrap() = query.to_string();
            if let Some(ui) = ui_weak.upgrade() {
                refresh_commands(&state.lock().unwrap(), &ui);
            }
        }
    });

    // ---- command drafts
    ui.on_add_trigger_changed({
        let state = Arc::clone(&state);
        move |value: SharedString| {
            *state.lock().unwrap().add_trigger.lock().unwrap() = value.to_string();
        }
    });

    ui.on_add_body_changed({
        let state = Arc::clone(&state);
        move |value: SharedString| {
            let s = state.lock().unwrap();
            if *s.add_kind.lock().unwrap() == 0 {
                *s.add_prompt.lock().unwrap() = value.to_string();
            } else {
                *s.add_value.lock().unwrap() = value.to_string();
            }
        }
    });

    ui.on_add_kind_changed({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move |kind: i32| {
            let (body, placeholder) = {
                let s = state.lock().unwrap();
                *s.add_kind.lock().unwrap() = kind;
                match kind {
                    0 => (
                        s.add_prompt.lock().unwrap().clone(),
                        "Describe how the text should change",
                    ),
                    1 => (s.add_value.lock().unwrap().clone(), "Replacement text"),
                    _ => (s.add_value.lock().unwrap().clone(), "Shell command to run"),
                }
            };
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_add_body(body.into());
                ui.set_add_placeholder(placeholder.into());
            }
        }
    });

    // ---- add command
    ui.on_add_command({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move || {
            let (trigger, kind, prompt, value) = {
                let s = state.lock().unwrap();
                (
                    s.add_trigger.lock().unwrap().trim().to_string(),
                    *s.add_kind.lock().unwrap(),
                    s.add_prompt.lock().unwrap().clone(),
                    s.add_value.lock().unwrap().clone(),
                )
            };
            let Some(ui) = ui_weak.upgrade() else { return };

            if trigger.is_empty() {
                toast(
                    &ui,
                    2,
                    "Missing trigger",
                    "Give the command a short trigger word.",
                );
                return;
            }
            if kind == 0 && prompt.trim().is_empty() {
                toast(&ui, 2, "Missing prompt", "Describe what the AI should do.");
                return;
            }
            if kind != 0 && value.trim().is_empty() {
                toast(&ui, 2, "Missing text", "Enter the replacement or command.");
                return;
            }

            {
                let s = state.lock().unwrap();
                let mut commands = s.commands.lock().unwrap();
                if commands.len() >= config::MAX_COMMANDS {
                    drop(commands);
                    toast(
                        &ui,
                        2,
                        "Limit reached",
                        "Flick supports up to 100 commands.",
                    );
                    return;
                }
                let command = match kind {
                    0 => Command::new_ai(&trigger, &prompt),
                    1 => Command::new_local(&trigger, &value),
                    _ => {
                        let mut command = Command::new_local(&trigger, &value);
                        command.set_kind(CommandKind::Shell);
                        command
                    }
                };
                commands.push(command);
                s.expanded.lock().unwrap().push(false);
                s.add_trigger.lock().unwrap().clear();
                s.add_prompt.lock().unwrap().clear();
                s.add_value.lock().unwrap().clear();
            }

            ui.set_add_trigger("".into());
            ui.set_add_body("".into());
            refresh_commands(&state.lock().unwrap(), &ui);
            toast(&ui, 1, "Command added", "Save changes to apply it.");
        }
    });

    // ---- expand / collapse
    ui.on_toggle_command({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move |index: i32| {
            {
                let s = state.lock().unwrap();
                let mut expanded = s.expanded.lock().unwrap();
                if let Some(flag) = expanded.get_mut(index.max(0) as usize) {
                    *flag = !*flag;
                }
            }
            if let Some(ui) = ui_weak.upgrade() {
                refresh_commands(&state.lock().unwrap(), &ui);
            }
        }
    });

    // ---- remove command
    ui.on_remove_command({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move |index: i32| {
            {
                let s = state.lock().unwrap();
                let mut commands = s.commands.lock().unwrap();
                let idx = index.max(0) as usize;
                if idx < commands.len() {
                    commands.remove(idx);
                }
                let mut expanded = s.expanded.lock().unwrap();
                if idx < expanded.len() {
                    expanded.remove(idx);
                }
            }
            if let Some(ui) = ui_weak.upgrade() {
                refresh_commands(&state.lock().unwrap(), &ui);
                toast(&ui, 1, "Command removed", "Save changes to apply it.");
            }
        }
    });

    // ---- sliders
    ui.on_temperature_changed({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move |value: f32| {
            state.lock().unwrap().cfg.lock().unwrap().temperature = value;
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_temperature_label(format!("{value:.2}").into());
            }
        }
    });

    ui.on_key_delay_changed({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move |value: f32| {
            state.lock().unwrap().cfg.lock().unwrap().key_delay = value.max(0.0) as u32;
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_key_delay_label(format!("{} ms", value as u32).into());
            }
        }
    });

    // ---- updates
    ui.on_check_updates({
        let ui_weak = ui.as_weak();
        let state = Arc::clone(&state);
        move || {
            let feed = state
                .lock()
                .unwrap()
                .cfg
                .lock()
                .unwrap()
                .update_feed
                .clone();
            let Some(ui) = ui_weak.upgrade() else { return };
            if feed.trim().is_empty() {
                ui.set_update_status(
                    "Automatic updates arrive with the next Flick release.".into(),
                );
                ui.set_update_color(faint());
                return;
            }
            ui.set_update_status("Checking…".into());
            ui.set_update_color(amber());
            let weak = ui_weak.clone();
            std::thread::spawn(move || {
                let result = updater::check(&feed, APP_VERSION);
                let Some(ui) = weak.upgrade() else { return };
                match result {
                    Ok(Some(info)) => {
                        ui.set_update_status(format!("Update available: {}", info.version).into());
                        ui.set_update_color(green());
                    }
                    Ok(None) => {
                        ui.set_update_status("You are up to date.".into());
                        ui.set_update_color(green());
                    }
                    Err(err) => {
                        ui.set_update_status(truncate(&err, 90));
                        ui.set_update_color(red());
                    }
                }
            });
        }
    });

    let command_count = state.lock().unwrap().commands.lock().unwrap().len();
    state.lock().unwrap().sync_expanded(command_count);
    refresh_all(&state.lock().unwrap(), &ui);

    // Native Win32 needs an explicit region; other Slint backends already
    // honor the root surface shape and keep this call as a no-op.
    ui.show()?;
    win::round_main_window("Flick", 14);

    ui.run()
}
