//! Custom dark and light palettes.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

use crate::model::{LogLevel, QueueStatus, ThemeMode};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub input: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub info: Color32,
}

pub fn palette(mode: ThemeMode) -> Palette {
    match mode {
        ThemeMode::Dark => Palette {
            bg: Color32::from_rgb(15, 17, 23),
            panel: Color32::from_rgb(20, 23, 31),
            card: Color32::from_rgb(25, 29, 39),
            card_hover: Color32::from_rgb(32, 37, 49),
            input: Color32::from_rgb(12, 14, 19),
            border: Color32::from_rgb(43, 49, 64),
            text: Color32::from_rgb(232, 236, 245),
            muted: Color32::from_rgb(139, 148, 167),
            accent: Color32::from_rgb(106, 75, 240),
            accent_soft: Color32::from_rgb(52, 42, 100),
            success: Color32::from_rgb(74, 222, 128),
            warning: Color32::from_rgb(251, 191, 36),
            error: Color32::from_rgb(248, 113, 113),
            info: Color32::from_rgb(96, 165, 250),
        },
        ThemeMode::Light => Palette {
            bg: Color32::from_rgb(244, 246, 251),
            panel: Color32::from_rgb(255, 255, 255),
            card: Color32::from_rgb(248, 250, 253),
            card_hover: Color32::from_rgb(240, 243, 250),
            input: Color32::from_rgb(238, 241, 247),
            border: Color32::from_rgb(218, 224, 236),
            text: Color32::from_rgb(27, 33, 48),
            muted: Color32::from_rgb(102, 112, 133),
            accent: Color32::from_rgb(91, 75, 214),
            accent_soft: Color32::from_rgb(232, 229, 255),
            success: Color32::from_rgb(22, 163, 74),
            warning: Color32::from_rgb(217, 119, 6),
            error: Color32::from_rgb(220, 38, 38),
            info: Color32::from_rgb(37, 99, 235),
        },
    }
}

/// Applies the complete egui style for the chosen mode.
pub fn apply(context: &egui::Context, mode: ThemeMode) {
    let palette = palette(mode);
    let mut style = (*context.style()).clone();

    let mut visuals = match mode {
        ThemeMode::Dark => Visuals::dark(),
        ThemeMode::Light => Visuals::light(),
    };

    visuals.override_text_color = Some(palette.text);
    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.panel;
    visuals.extreme_bg_color = palette.input;
    visuals.faint_bg_color = palette.card;
    visuals.code_bg_color = palette.input;
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.error;
    visuals.selection.bg_fill = palette.accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent);

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.corner_radius = CornerRadius::same(8);
    widgets.noninteractive.bg_fill = palette.panel;
    widgets.noninteractive.weak_bg_fill = palette.panel;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.muted);

    widgets.inactive.corner_radius = CornerRadius::same(8);
    widgets.inactive.bg_fill = palette.card;
    widgets.inactive.weak_bg_fill = palette.card;
    widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text);

    widgets.hovered.corner_radius = CornerRadius::same(8);
    widgets.hovered.bg_fill = palette.card_hover;
    widgets.hovered.weak_bg_fill = palette.card_hover;
    widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    widgets.hovered.fg_stroke = Stroke::new(1.0_f32, palette.text);

    widgets.active.corner_radius = CornerRadius::same(8);
    widgets.active.bg_fill = palette.accent_soft;
    widgets.active.weak_bg_fill = palette.accent_soft;
    widgets.active.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    widgets.active.fg_stroke = Stroke::new(1.0_f32, palette.text);

    widgets.open.corner_radius = CornerRadius::same(8);
    widgets.open.bg_fill = palette.accent_soft;
    widgets.open.weak_bg_fill = palette.accent_soft;
    widgets.open.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    widgets.open.fg_stroke = Stroke::new(1.0_f32, palette.text);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(40.0, 30.0);
    style.spacing.indent = 18.0;

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(23.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.0, FontFamily::Monospace),
    );

    context.set_style(style);
}

/// Adds Windows system fonts after egui's bundled ones. The bundled fonts
/// have no glyph for arrows or most symbols, so workshop titles, item names,
/// and downloader output showed as empty boxes.
pub fn install_fonts(context: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        (
            "segoe-ui",
            "C:\\Windows\\Fonts\\segoeui.ttf",
            egui::FontFamily::Proportional,
        ),
        (
            "segoe-symbol",
            "C:\\Windows\\Fonts\\seguisym.ttf",
            egui::FontFamily::Proportional,
        ),
        (
            "consolas",
            "C:\\Windows\\Fonts\\consola.ttf",
            egui::FontFamily::Monospace,
        ),
        // Workshop titles are frequently Chinese, Japanese, or Korean. Without
        // a CJK face those names render as empty boxes.
        (
            "microsoft-yahei",
            "C:\\Windows\\Fonts\\msyh.ttc",
            egui::FontFamily::Proportional,
        ),
    ];

    for (name, path, family) in candidates {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        fonts
            .font_data
            .insert(name.to_owned(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(family)
            .or_default()
            .push(name.to_owned());
    }

    context.set_fonts(fonts);
}

pub fn status_color(status: QueueStatus, palette: &Palette) -> Color32 {
    match status {
        QueueStatus::Queued => palette.muted,
        QueueStatus::Preparing
        | QueueStatus::Downloading
        | QueueStatus::Inspecting
        | QueueStatus::Installing => palette.accent,
        QueueStatus::Cancelling => palette.warning,
        QueueStatus::Installed => palette.success,
        QueueStatus::Failed => palette.error,
        QueueStatus::Cancelled => palette.muted,
    }
}

pub fn log_color(level: LogLevel, palette: &Palette) -> Color32 {
    match level {
        LogLevel::Info => palette.text,
        LogLevel::Muted => palette.muted,
        LogLevel::Accent => palette.accent,
        LogLevel::Success => palette.success,
        LogLevel::Warning => palette.warning,
        LogLevel::Error => palette.error,
    }
}

/// Two-pixel accent outline used wherever keyboard focus must stay visible.
pub fn focus_stroke(palette: &Palette) -> Stroke {
    Stroke::new(2.0_f32, palette.accent)
}
