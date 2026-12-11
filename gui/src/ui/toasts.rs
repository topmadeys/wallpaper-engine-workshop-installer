//! Floating success, error, and info notifications.

use egui::{
    Align, Align2, Area, Color32, Frame, Id, Label, Layout, Margin, Order, RichText, Stroke,
};

use crate::i18n;
use crate::model::{Toast, ToastAction, ToastKind};
use crate::theme::Palette;

pub enum ToastResponse {
    Action { toast_id: u64, action: ToastAction },
    Dismiss(u64),
}

pub fn show(context: &egui::Context, toasts: &[Toast], palette: &Palette) -> Vec<ToastResponse> {
    let mut responses = Vec::new();
    if toasts.is_empty() {
        return responses;
    }

    Area::new(Id::new("toasts"))
        .anchor(Align2::RIGHT_TOP, egui::vec2(-18.0, 18.0))
        .order(Order::Middle)
        .show(context, |ui| {
            ui.set_width(360.0);

            for toast in toasts {
                let color = toast_color(toast.kind, palette);
                let _ = ui.scope(|ui| {
                    ui.set_opacity(toast_opacity(toast));
                    ui.set_width(360.0);

                    Frame::new()
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.6)))
                        .corner_radius(12)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(toast.title.as_str())
                                        .size(14.0)
                                        .strong()
                                        .color(color),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button(i18n::t("common.dismiss")).clicked() {
                                        responses.push(ToastResponse::Dismiss(toast.id));
                                    }
                                });
                            });

                            ui.add(
                                Label::new(
                                    RichText::new(toast.message.as_str())
                                        .size(12.0)
                                        .color(palette.text),
                                )
                                .wrap(),
                            );

                            if let Some(action) = &toast.action {
                                ui.add_space(7.0);
                                if ui.button(action_label(action)).clicked() {
                                    responses.push(ToastResponse::Action {
                                        toast_id: toast.id,
                                        action: action.clone(),
                                    });
                                }
                            }
                        });
                });

                ui.add_space(8.0);
            }
        });

    responses
}

fn toast_color(kind: ToastKind, palette: &Palette) -> Color32 {
    match kind {
        ToastKind::Success => palette.success,
        ToastKind::Error => palette.error,
        ToastKind::Info => palette.info,
    }
}

fn toast_opacity(toast: &Toast) -> f32 {
    let fade_in = (toast.age / 0.18).clamp(0.0, 1.0);
    let fade_out = ((toast.ttl - toast.age) / 0.45).clamp(0.0, 1.0);
    fade_in.min(fade_out)
}

fn action_label(action: &ToastAction) -> &'static str {
    match action {
        ToastAction::OpenFolder(_) => i18n::t("common.open_folder"),
        ToastAction::Retry(_) => i18n::t("common.retry"),
        ToastAction::OpenSettings => i18n::t("common.open_settings"),
    }
}
