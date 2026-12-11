//! Flick's visual language.
//!
//! A quiet, dense dark UI: one accent, one type family (the native Segoe UI),
//! an 8 px spacing rhythm, and hairline borders instead of heavy shadows.

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Painter, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use elegance::Theme;

// ---------------------------------------------------------------- palette

pub const BG: Color32 = Color32::from_rgb(11, 14, 19);
pub const SIDEBAR: Color32 = Color32::from_rgb(15, 19, 26);
pub const CARD: Color32 = Color32::from_rgb(20, 25, 33);
pub const CARD_HOVER: Color32 = Color32::from_rgb(25, 31, 40);
pub const INPUT_BG: Color32 = Color32::from_rgb(13, 17, 23);
pub const ROW_HOVER: Color32 = Color32::from_rgb(28, 35, 45);
pub const BORDER: Color32 = Color32::from_rgb(38, 46, 59);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(29, 36, 46);

pub const TEXT: Color32 = Color32::from_rgb(233, 238, 245);
pub const MUTED: Color32 = Color32::from_rgb(157, 170, 186);
pub const FAINT: Color32 = Color32::from_rgb(110, 123, 139);

pub const AMBER: Color32 = Color32::from_rgb(255, 201, 74);
pub const AMBER_HOVER: Color32 = Color32::from_rgb(255, 213, 105);
pub fn amber_dim() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 201, 74, 26)
}
pub const ON_AMBER: Color32 = Color32::from_rgb(34, 26, 7);
pub const GREEN: Color32 = Color32::from_rgb(74, 201, 128);
pub const RED: Color32 = Color32::from_rgb(242, 108, 108);
pub const BLUE: Color32 = Color32::from_rgb(106, 168, 255);

pub const CHART_COLORS: [Color32; 8] = [
    Color32::from_rgb(255, 201, 74),
    Color32::from_rgb(106, 168, 255),
    Color32::from_rgb(74, 201, 128),
    Color32::from_rgb(201, 146, 255),
    Color32::from_rgb(255, 137, 112),
    Color32::from_rgb(92, 214, 214),
    Color32::from_rgb(238, 160, 214),
    Color32::from_rgb(178, 196, 112),
];

// ---------------------------------------------------------------- metrics

pub const SIDEBAR_W: f32 = 192.0;
pub const CONTENT_PAD_X: f32 = 24.0;
pub const CONTENT_PAD_Y: f32 = 18.0;
pub const CARD_PAD: i8 = 14;
pub const CONTROL_H: f32 = 30.0;
pub const GAP_S: f32 = 6.0;
pub const GAP_M: f32 = 10.0;
pub const GAP_L: f32 = 16.0;

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn heading(text: impl Into<String>) -> RichText {
    RichText::new(text).size(21.0).family(semibold()).color(TEXT)
}

pub fn section(text: impl Into<String>) -> RichText {
    RichText::new(text).size(13.0).family(semibold()).color(TEXT)
}

pub fn label(text: impl Into<String>) -> RichText {
    RichText::new(text).size(11.5).color(MUTED)
}

pub fn value(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).size(size).family(semibold()).color(TEXT)
}

// ---------------------------------------------------------------- install

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);

    let mut theme = Theme::slate();
    theme.palette.bg = BG;
    theme.palette.card = CARD;
    theme.palette.input_bg = INPUT_BG;
    theme.palette.border = BORDER;
    theme.palette.text = TEXT;
    theme.palette.text_muted = MUTED;
    theme.palette.text_faint = FAINT;
    theme.palette.blue = AMBER;
    theme.palette.blue_hover = AMBER_HOVER;
    theme.palette.amber = AMBER;
    theme.palette.amber_hover = AMBER_HOVER;
    theme.palette.focus = AMBER;
    theme.palette.green = GREEN;
    theme.palette.red = RED;
    theme.typography.body = 13.0;
    theme.typography.button = 12.5;
    theme.typography.label = 11.5;
    theme.typography.small = 11.0;
    theme.typography.heading = 16.0;
    theme.control_radius = 8.0;
    theme.card_radius = 10.0;
    theme.card_padding = 14.0;
    theme.control_padding_y = 6.0;
    theme.install(ctx);

    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(11.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.combo_width = 200.0;
        style.spacing.menu_margin = Margin::same(6);
        style.visuals.window_fill = CARD;
        style.visuals.window_stroke = Stroke::new(1.0, BORDER);
        style.visuals.extreme_bg_color = INPUT_BG;
        style.visuals.panel_fill = BG;
        style.visuals.text_cursor.stroke = Stroke::new(1.5, AMBER);
        style.visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(255, 201, 74, 55);
        style.visuals.selection.stroke = Stroke::new(1.0, AMBER);
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        style.visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
        style.visuals.popup_shadow = egui::epaint::Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0, 0, 0, 110),
        };
    });
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let regular_data = std::fs::read("C:\\Windows\\Fonts\\segoeui.ttf").ok();
    let semibold_data = std::fs::read("C:\\Windows\\Fonts\\seguisb.ttf")
        .or_else(|_| std::fs::read("C:\\Windows\\Fonts\\segoeuib.ttf"))
        .ok();

    if let Some(data) = regular_data {
        fonts
            .font_data
            .insert("segoe".to_string(), egui::FontData::from_owned(data).into());
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "segoe".to_string());
        }
    }
    if let Some(data) = semibold_data {
        fonts
            .font_data
            .insert("segoe-semibold".to_string(), egui::FontData::from_owned(data).into());
        fonts
            .families
            .insert(semibold_family(), vec!["segoe-semibold".to_string()]);
    }
    ctx.set_fonts(fonts);
}

fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

// ---------------------------------------------------------------- surfaces

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(CARD_PAD))
}

pub fn inset() -> egui::Frame {
    egui::Frame::new()
        .fill(INPUT_BG)
        .stroke(Stroke::new(1.0, BORDER_SOFT))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
}

/// Title + subtitle on the left, right-aligned actions on the same baseline.
pub fn page_header(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    actions: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.add_space(1.0);
            ui.label(heading(title));
            ui.add_space(2.0);
            ui.label(RichText::new(subtitle).size(12.0).color(MUTED));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), actions);
    });
    ui.add_space(GAP_L);
}

pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(section(text));
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(12.0).color(MUTED));
}

pub fn faint(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(11.0).color(FAINT));
}

pub fn body(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(12.5).color(TEXT));
}

pub fn full_width_separator(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, BORDER_SOFT));
}

pub fn kv(ui: &mut Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(11.5).color(FAINT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).size(11.5).color(MUTED));
        });
    });
}

// ---------------------------------------------------------------- buttons

pub fn primary_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(
        egui::Button::new(
            RichText::new(text.into())
                .size(12.5)
                .family(semibold())
                .color(ON_AMBER),
        )
        .fill(AMBER)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(vec2(0.0, CONTROL_H)),
    )
}

pub fn secondary_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text.into()).size(12.0).color(TEXT))
            .fill(Color32::from_rgb(29, 36, 47))
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, CONTROL_H)),
    )
}

pub fn ghost_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text.into()).size(11.5).color(MUTED)).frame(false),
    )
}

pub fn danger_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text.into()).size(11.5).color(RED))
            .fill(Color32::from_rgba_unmultiplied(242, 108, 108, 14))
            .stroke(Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(242, 108, 108, 70),
            ))
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 26.0)),
    )
}

pub fn link_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text.into()).size(11.5).color(AMBER)).frame(false),
    )
}

/// The one deliberately loud control: pausing and resuming the global hook.
pub fn pause_button(ui: &mut Ui, paused: bool) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let (fill, border, fg, label, icon) = if paused {
        (AMBER, AMBER, ON_AMBER, "Resume triggers", Icon::Play)
    } else {
        (
            Color32::from_rgba_unmultiplied(255, 201, 74, 16),
            Color32::from_rgba_unmultiplied(255, 201, 74, 90),
            AMBER,
            "Pause triggers",
            Icon::Pause,
        )
    };
    let fill = if response.hovered() && !paused {
        Color32::from_rgba_unmultiplied(255, 201, 74, 28)
    } else {
        fill
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(9), fill, Stroke::new(1.0, border), StrokeKind::Middle);
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        Vec2::splat(15.0),
    );
    paint_icon(&painter, icon_rect, icon, fg);
    painter.text(
        egui::pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.5, semibold()),
        fg,
    );
    response
}

pub fn badge(ui: &mut Ui, text: impl Into<String>, fg: Color32, bg: Color32) -> Response {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(fg));
        })
        .response
}

pub fn status_pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            18,
        ))
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 60),
        ))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.0, color);
                ui.label(RichText::new(text).size(11.0).color(color));
            });
        })
        .response
}

// ---------------------------------------------------------------- nav

pub fn nav_button(ui: &mut Ui, label: &str, icon: Icon, selected: bool) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let fg = if selected { TEXT } else { MUTED };
    if selected {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(255, 201, 74, 22),
        );
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min + vec2(0.0, 7.0), vec2(3.0, 18.0)),
            CornerRadius::same(2),
            AMBER,
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), ROW_HOVER);
    }
    let painter = ui.painter_at(rect);
    paint_icon(
        &painter,
        Rect::from_center_size(
            egui::pos2(rect.left() + 20.0, rect.center().y),
            Vec2::splat(15.0),
        ),
        icon,
        if selected { AMBER } else { FAINT },
    );
    painter.text(
        egui::pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(
            12.5,
            if selected { semibold() } else { FontFamily::Proportional },
        ),
        fg,
    );
    response
}

// ---------------------------------------------------------------- icons

#[derive(Clone, Copy, Debug)]
pub enum Icon {
    Home,
    Layers,
    Terminal,
    Sliders,
    Plus,
    Search,
    ChevronDown,
    ChevronRight,
    Pause,
    Play,
    Refresh,
    Trash,
    Check,
    External,
}

pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), ROW_HOVER);
    }
    paint_icon(
        &ui.painter_at(rect),
        rect.shrink(6.0),
        icon,
        MUTED,
    );
    response.on_hover_text(tip)
}

pub fn paint_icon(painter: &Painter, rect: Rect, kind: Icon, color: Color32) {
    let stroke = Stroke::new((rect.width() * 0.085).max(1.0), color);
    let p = |x: f32, y: f32| {
        egui::pos2(
            rect.left() + rect.width() * x / 16.0,
            rect.top() + rect.height() * y / 16.0,
        )
    };
    let line = |points: Vec<egui::Pos2>| {
        painter.add(egui::Shape::line(points, stroke));
    };
    match kind {
        Icon::Home => {
            line(vec![p(2.0, 7.5), p(8.0, 2.0), p(14.0, 7.5)]);
            line(vec![
                p(3.8, 6.5),
                p(3.8, 13.8),
                p(12.2, 13.8),
                p(12.2, 6.5),
            ]);
            line(vec![p(6.5, 13.8), p(6.5, 10.0), p(9.5, 10.0), p(9.5, 13.8)]);
        }
        Icon::Layers => {
            line(vec![p(2.0, 5.2), p(8.0, 1.8), p(14.0, 5.2), p(8.0, 8.6), p(2.0, 5.2)]);
            line(vec![p(2.0, 8.6), p(8.0, 12.0), p(14.0, 8.6)]);
            line(vec![p(2.0, 12.0), p(8.0, 15.4), p(14.0, 12.0)]);
        }
        Icon::Terminal => {
            painter.rect_stroke(
                Rect::from_min_max(p(1.6, 2.6), p(14.4, 13.4)),
                CornerRadius::same(3),
                stroke,
                StrokeKind::Middle,
            );
            line(vec![p(4.0, 5.6), p(6.4, 8.0), p(4.0, 10.4)]);
            line(vec![p(8.4, 10.4), p(12.0, 10.4)]);
        }
        Icon::Sliders => {
            for (y, knob) in [(4.0, 5.0), (8.0, 11.0), (12.0, 6.5)] {
                line(vec![p(2.0, y), p(14.0, y)]);
                painter.circle_filled(p(knob, y), rect.width() * 0.13, SIDEBAR);
                painter.circle_stroke(p(knob, y), rect.width() * 0.13, stroke);
            }
        }
        Icon::Plus => {
            line(vec![p(8.0, 3.0), p(8.0, 13.0)]);
            line(vec![p(3.0, 8.0), p(13.0, 8.0)]);
        }
        Icon::Search => {
            painter.circle_stroke(p(7.0, 7.0), rect.width() * 0.30, stroke);
            line(vec![p(10.4, 10.4), p(14.0, 14.0)]);
        }
        Icon::ChevronDown => {
            line(vec![p(4.0, 6.0), p(8.0, 10.0), p(12.0, 6.0)]);
        }
        Icon::ChevronRight => {
            line(vec![p(6.0, 4.0), p(10.0, 8.0), p(6.0, 12.0)]);
        }
        Icon::Pause => {
            painter.rect_filled(
                Rect::from_min_max(p(4.2, 3.0), p(6.6, 13.0)),
                CornerRadius::same(2),
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(p(9.4, 3.0), p(11.8, 13.0)),
                CornerRadius::same(2),
                color,
            );
        }
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(4.6, 2.8), p(12.6, 8.0), p(4.6, 13.2)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Refresh => {
            let center = p(8.0, 8.0);
            let radius = rect.width() * 0.36;
            let mut points = Vec::new();
            for step in 0..=24 {
                let angle = (-35.0_f32 + step as f32 * 290.0 / 24.0).to_radians();
                points.push(egui::pos2(
                    center.x + radius * angle.cos(),
                    center.y + radius * angle.sin(),
                ));
            }
            line(points);
            line(vec![p(11.6, 1.6), p(12.6, 5.6), p(8.8, 6.0)]);
        }
        Icon::Trash => {
            line(vec![p(2.6, 4.0), p(13.4, 4.0)]);
            line(vec![p(6.0, 4.0), p(6.4, 2.0), p(9.6, 2.0), p(10.0, 4.0)]);
            line(vec![p(3.8, 4.0), p(4.4, 13.6), p(11.6, 13.6), p(12.2, 4.0)]);
            line(vec![p(6.6, 6.4), p(6.9, 11.4)]);
            line(vec![p(9.4, 6.4), p(9.1, 11.4)]);
        }
        Icon::Check => {
            line(vec![p(3.0, 8.4), p(6.4, 11.8), p(13.0, 4.4)]);
        }
        Icon::External => {
            line(vec![p(9.0, 2.6), p(13.4, 2.6), p(13.4, 7.0)]);
            line(vec![p(13.0, 3.0), p(7.0, 9.0)]);
            line(vec![
                p(11.0, 8.6),
                p(11.0, 13.4),
                p(2.6, 13.4),
                p(2.6, 5.0),
                p(7.4, 5.0),
            ]);
        }
    }
}

// ---------------------------------------------------------------- misc

pub fn empty_state(ui: &mut Ui, heading: &str, body: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(22.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), Sense::hover());
        let painter = ui.painter();
        painter.circle_stroke(
            rect.center(),
            rect.width() / 2.0,
            egui::Stroke::new(1.5, egui::Color32::from_rgba_unmultiplied(255, 201, 74, 80)),
        );
        painter.circle_filled(rect.center(), 5.0, AMBER);
        ui.add_space(10.0);
        ui.label(RichText::new(heading).size(14.0).strong().color(TEXT));
        ui.add_space(3.0);
        ui.label(RichText::new(body).size(12.0).color(MUTED));
        ui.add_space(18.0);
    });
}

pub fn dot_color(kind: crate::shared::ToastKind) -> Color32 {
    use crate::shared::ToastKind;
    match kind {
        ToastKind::Info => BLUE,
        ToastKind::Success => GREEN,
        ToastKind::Warning => AMBER,
        ToastKind::Error => RED,
    }
}

pub fn level_color(level: crate::shared::LogLevel) -> Color32 {
    use crate::shared::LogLevel;
    match level {
        LogLevel::Info => MUTED,
        LogLevel::Success => GREEN,
        LogLevel::Warn => AMBER,
        LogLevel::Error => RED,
    }
}

pub fn dots_frame(seconds: f64) -> &'static str {
    const FRAMES: [&str; 4] = ["\u{00B7}  ", "\u{00B7}\u{00B7} ", "\u{00B7}\u{00B7}\u{00B7}", "   "];
    let step = (seconds * 3.0) as usize;
    FRAMES[step % FRAMES.len()]
}

pub fn format_count(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn command_color(name: &str) -> Color32 {
    let mut hash: u32 = 2166136261;
    for byte in name.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16777619);
    }
    CHART_COLORS[(hash as usize) % CHART_COLORS.len()]
}

pub fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

pub fn logo(ui: &mut Ui, texture: &egui::TextureHandle, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if texture.size()[0] > 0 {
        ui.painter().image(
            texture.id(),
            rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            AMBER,
        );
    }
    response
}

/// Stacked seven-day bar chart with a quiet grid and hover details.
pub fn stacked_chart(
    ui: &mut Ui,
    days: &[(crate::date::LocalDate, std::collections::BTreeMap<String, u64>)],
    order: &[String],
    height: f32,
) {
    let width = ui.available_width().max(220.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let label_h = 18.0;
    let plot = Rect::from_min_max(
        rect.min + vec2(30.0, 14.0),
        rect.max - vec2(4.0, label_h),
    );
    let max_total = days
        .iter()
        .map(|(_, counts)| counts.values().sum::<u64>())
        .max()
        .unwrap_or(0)
        .max(1) as f32;

    for step in 0..=3 {
        let t = step as f32 / 3.0;
        let y = plot.bottom() - plot.height() * t;
        painter.line_segment(
            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 12)),
        );
        painter.text(
            egui::pos2(plot.left() - 7.0, y),
            Align2::RIGHT_CENTER,
            ((max_total * t).round() as u64).to_string(),
            FontId::proportional(9.5),
            FAINT,
        );
    }

    let slot = plot.width() / days.len().max(1) as f32;
    let bar_w = (slot * 0.44).clamp(12.0, 34.0);
    let mut hovered: Option<String> = None;

    for (index, (day, counts)) in days.iter().enumerate() {
        let center_x = plot.left() + slot * index as f32 + slot / 2.0;
        let total: u64 = counts.values().sum();
        let mut y = plot.bottom();
        for name in order {
            let count = counts.get(name).copied().unwrap_or(0);
            if count == 0 {
                continue;
            }
            let h = (count as f32 / max_total) * plot.height();
            let bar = Rect::from_min_max(
                egui::pos2(center_x - bar_w / 2.0, y - h),
                egui::pos2(center_x + bar_w / 2.0, y),
            );
            painter.rect_filled(bar, CornerRadius::same(3), command_color(name));
            y -= h;
        }
        if total > 0 {
            painter.text(
                egui::pos2(center_x, y - 5.0),
                Align2::CENTER_BOTTOM,
                total.to_string(),
                FontId::proportional(9.5),
                MUTED,
            );
        }
        painter.text(
            egui::pos2(center_x, plot.bottom() + 9.0),
            Align2::CENTER_CENTER,
            day.weekday_short(),
            FontId::proportional(10.0),
            if index + 1 == days.len() { TEXT } else { FAINT },
        );
        let hit = Rect::from_min_max(
            egui::pos2(center_x - slot / 2.0, plot.top()),
            egui::pos2(center_x + slot / 2.0, plot.bottom()),
        );
        if response.hovered() && ui.rect_contains_pointer(hit) {
            let lines = if counts.is_empty() {
                "No commands".to_string()
            } else {
                order
                    .iter()
                    .filter_map(|name| {
                        counts
                            .get(name)
                            .filter(|c| **c > 0)
                            .map(|c| format!("{name}  {c}"))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            hovered = Some(format!("{}\n{lines}", day.pretty()));
        }
    }

    if let Some(text) = hovered {
        egui::Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            egui::Id::new("flick_chart_tip"),
            egui::PopupAnchor::Pointer,
        )
        .show(|ui| {
            ui.label(RichText::new(text).size(11.0).color(TEXT));
        });
    }
}
