//! Small shared widgets and layout helpers.

use egui::{Color32, CornerRadius, Frame, Label, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};

use crate::model::{FriendlyError, LogLevel, QueueStatus};
use crate::theme::{status_color, Palette};

pub fn card_frame(palette: &Palette) -> Frame {
    Frame::new()
        .fill(palette.card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 14))
}

pub fn section_heading(ui: &mut Ui, title: &str, subtitle: &str, palette: &Palette) {
    ui.label(RichText::new(title).size(16.0).strong().color(palette.text));
    ui.label(RichText::new(subtitle).size(12.0).color(palette.muted));
}

pub fn field_label(ui: &mut Ui, label: &str, hint: &str, palette: &Palette) {
    ui.label(RichText::new(label).size(12.5).strong().color(palette.text));
    if !hint.is_empty() {
        ui.label(RichText::new(hint).size(11.5).color(palette.muted));
    }
}

pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(11.0), color);
    let size = galley.size() + Vec2::new(16.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());

    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        color.gamma_multiply(0.16),
        Stroke::new(1.0_f32, color.gamma_multiply(0.55)),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
}

pub fn status_badge(ui: &mut Ui, status: QueueStatus, palette: &Palette) {
    badge(ui, status.label(), status_color(status, palette));
}

/// A thin custom progress bar so the fill color can follow the item status.
pub fn progress_bar(ui: &mut Ui, fraction: f32, color: Color32, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 7.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), palette.input);

    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let filled =
            Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
        painter.rect_filled(filled, CornerRadius::same(4), color);
    }
}

pub fn error_callout(ui: &mut Ui, error: &FriendlyError, palette: &Palette) {
    callout(ui, palette.error, &error.title, &error.detail, palette);
    if let Some(hint) = &error.hint {
        ui.label(RichText::new(hint).size(11.5).color(palette.muted));
    }
}

pub fn callout(ui: &mut Ui, color: Color32, title: &str, message: &str, palette: &Palette) {
    Frame::new()
        .fill(color.gamma_multiply(0.09))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.4)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(12.5).strong().color(color));
            ui.add(Label::new(RichText::new(message).size(12.0).color(palette.text)).wrap());
        });
}

/// Draws a centered empty state.
pub fn empty_state(ui: &mut Ui, palette: &Palette, title: &str, body: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(52.0);
        ui.label(RichText::new(title).size(18.0).strong().color(palette.text));
        ui.add_space(2.0);
        ui.add(Label::new(RichText::new(body).size(13.0).color(palette.muted)).wrap());
        ui.add_space(52.0);
    });
}

pub fn tab_button(
    ui: &mut Ui,
    selected: bool,
    label: &str,
    badge_text: Option<&str>,
    has_warning: bool,
    palette: &Palette,
) -> bool {
    let font_size = 13.5;
    let mut text = RichText::new(label).size(font_size);
    if selected {
        text = text.strong().color(palette.text);
    } else {
        text = text.color(palette.muted);
    }

    let mut button = egui::Button::new(text)
        .corner_radius(CornerRadius::same(7))
        .min_size(Vec2::new(0.0, 30.0));

    if selected {
        button = button
            .fill(palette.card)
            .stroke(Stroke::new(1.0_f32, palette.border));
    } else {
        button = button.fill(Color32::TRANSPARENT).stroke(Stroke::NONE);
    }

    let response = ui.add(button);
    let clicked = response.clicked();

    if let Some(badge_str) = badge_text {
        let badge_color = if selected {
            palette.accent
        } else {
            palette.muted
        };
        badge(ui, badge_str, badge_color);
    }

    if has_warning {
        badge(ui, "!", palette.warning);
    }

    clicked
}

pub fn level_badge(ui: &mut Ui, level: LogLevel, palette: &Palette) {
    let (label, color) = match level {
        LogLevel::Info => ("INFO", palette.info),
        LogLevel::Muted => ("LOG", palette.muted),
        LogLevel::Accent => ("APP", palette.accent),
        LogLevel::Success => ("OK", palette.success),
        LogLevel::Warning => ("WARN", palette.warning),
        LogLevel::Error => ("ERR", palette.error),
    };
    badge(ui, label, color);
}

pub fn path_verification_badge(
    ui: &mut Ui,
    verified: bool,
    exists_label: &str,
    missing_label: &str,
    palette: &Palette,
) {
    if verified {
        badge(ui, exists_label, palette.success);
    } else {
        badge(ui, missing_label, palette.warning);
    }
}
