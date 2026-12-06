//! Queue cards with live progress, cancellation, retry, and install actions.

use std::path::PathBuf;

use egui::{Align, Button, Layout, RichText, Spinner, Ui};

use crate::model::{relative_time, QueueItem, QueueStatus};
use crate::theme::{status_color, Palette};
use crate::ui::widgets;

pub enum QueueAction {
    Cancel(u64),
    Retry(u64),
    Remove(u64),
    OpenFolder(PathBuf),
    OpenWorkshop(String),
    CopyId(String),
}

pub fn show(ui: &mut Ui, items: &[QueueItem], palette: &Palette, time: f32) -> Option<QueueAction> {
    if items.is_empty() {
        widgets::empty_state(
            ui,
            palette,
            "Nothing in the queue",
            "Paste a Workshop link above, or drop one anywhere in the window.",
        );
        return None;
    }

    let mut action = None;

    for item in items {
        let color = status_color(item.status, palette);
        let pulse = if item.status.is_running() {
            0.92 + 0.08 * (time * 2.2).sin().abs()
        } else {
            1.0
        };

        widgets::card_frame(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(item.display_title())
                            .size(16.0)
                            .strong()
                            .color(palette.text),
                    );
                    ui.horizontal(|ui| {
                        let id_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(format!("#{}", item.workshop_id))
                                        .monospace()
                                        .size(11.5)
                                        .color(palette.accent),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .on_hover_text("Click to copy Workshop ID");
                        if id_resp.clicked() {
                            action = Some(QueueAction::CopyId(item.workshop_id.clone()));
                        }

                        ui.label(
                            RichText::new(format!("- added {}", relative_time(item.added_at)))
                                .size(11.0)
                                .color(palette.muted),
                        );

                        if item.attempts > 1 {
                            ui.label(
                                RichText::new(format!("- attempt {}", item.attempts))
                                    .size(11.0)
                                    .color(palette.muted),
                            );
                        }
                        if let Some(target) = &item.target {
                            let folder = target
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| target.display().to_string());
                            let _ = ui
                                .label(
                                    RichText::new(format!("- folder: {folder}"))
                                        .size(11.0)
                                        .color(palette.muted),
                                )
                                .on_hover_text(target.display().to_string());
                        }
                    });
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    widgets::status_badge(ui, item.status, palette);
                    if item.status.is_running() || item.status == QueueStatus::Cancelling {
                        ui.add(Spinner::new().size(14.0).color(color));
                    }
                });
            });

            ui.add_space(5.0);

            if item.status == QueueStatus::Queued {
                ui.label(
                    RichText::new(item.phase.as_str())
                        .size(12.0)
                        .color(palette.muted),
                );
            } else {
                widgets::progress_bar(
                    ui,
                    item.shown_progress,
                    color.gamma_multiply(pulse),
                    palette,
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(item.phase.as_str())
                            .size(12.0)
                            .color(palette.muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(item.progress_text())
                                .monospace()
                                .size(11.5)
                                .color(color),
                        );
                    });
                });
            }

            if let Some(error) = &item.error {
                ui.add_space(4.0);
                widgets::error_callout(ui, error, palette);
            }

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                match item.status {
                    QueueStatus::Queued | QueueStatus::Preparing | QueueStatus::Downloading => {
                        if ui.button("Cancel").clicked() {
                            action = Some(QueueAction::Cancel(item.job_id));
                        }
                    }
                    QueueStatus::Cancelling => {
                        ui.label(
                            RichText::new("Stopping the download...")
                                .size(12.0)
                                .color(palette.warning),
                        );
                    }
                    QueueStatus::Inspecting | QueueStatus::Installing => {
                        ui.label(
                            RichText::new("Finishing installation...")
                                .size(12.0)
                                .color(palette.muted),
                        );
                    }
                    QueueStatus::Installed => {
                        if ui.button("Open folder").clicked() {
                            if let Some(target) = &item.target {
                                action = Some(QueueAction::OpenFolder(target.clone()));
                            }
                        }
                        if ui.button("Install again").clicked() {
                            action = Some(QueueAction::Retry(item.job_id));
                        }
                        if ui.button("Remove").clicked() {
                            action = Some(QueueAction::Remove(item.job_id));
                        }
                    }
                    QueueStatus::Failed | QueueStatus::Cancelled => {
                        if ui
                            .add(Button::new(RichText::new("Retry").strong()))
                            .clicked()
                        {
                            action = Some(QueueAction::Retry(item.job_id));
                        }
                        if ui.button("Remove").clicked() {
                            action = Some(QueueAction::Remove(item.job_id));
                        }
                    }
                }

                if ui.button("View on Workshop").clicked() {
                    action = Some(QueueAction::OpenWorkshop(item.workshop_id.clone()));
                }
                if ui.button("Copy ID").clicked() {
                    action = Some(QueueAction::CopyId(item.workshop_id.clone()));
                }
            });
        });

        ui.add_space(8.0);
    }

    action
}
