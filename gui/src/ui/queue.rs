//! Queue toolbar and cards with live progress, cancellation, retry, and
//! install actions.

use std::path::PathBuf;

use egui::{Align, Button, Layout, RichText, Spinner, Ui};

use crate::i18n;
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
    ClearFinished,
    RetryFailed,
    TogglePause,
}

pub struct QueueToolbar {
    pub total: usize,
    pub finished: usize,
    pub failed: usize,
    pub paused: bool,
}

pub fn toolbar(ui: &mut Ui, state: QueueToolbar, palette: &Palette) -> Option<QueueAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(i18n::t("queue.item_count").replace("{}", &state.total.to_string()))
                .size(12.0)
                .color(palette.muted),
        );
        if state.paused {
            widgets::badge(ui, i18n::t("queue.paused"), palette.warning);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let resume = state.paused;
            let label = if resume {
                i18n::t("queue.resume")
            } else {
                i18n::t("queue.pause")
            };
            if ui.button(label).clicked() {
                action = Some(QueueAction::TogglePause);
            }

            if state.failed > 0 && ui.button(i18n::t("queue.retry_failed")).clicked() {
                action = Some(QueueAction::RetryFailed);
            }

            if state.finished > 0 && ui.button(i18n::t("queue.clear_finished")).clicked() {
                action = Some(QueueAction::ClearFinished);
            }
        });
    });

    action
}

pub fn show(ui: &mut Ui, items: &[QueueItem], palette: &Palette, time: f32) -> Option<QueueAction> {
    if items.is_empty() {
        widgets::empty_state(
            ui,
            palette,
            i18n::t("queue.empty_title"),
            i18n::t("queue.empty_body"),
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
                    ui.horizontal_wrapped(|ui| {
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
                        if let Some(transfer) = item.transfer_text() {
                            ui.label(RichText::new(transfer).size(11.5).color(palette.muted));
                        }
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
                        if ui.button(i18n::t("queue.cancel")).clicked() {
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
                        if ui.button(i18n::t("queue.open_folder")).clicked() {
                            if let Some(target) = &item.target {
                                action = Some(QueueAction::OpenFolder(target.clone()));
                            }
                        }
                        if ui.button("Install again").clicked() {
                            action = Some(QueueAction::Retry(item.job_id));
                        }
                        if ui.button(i18n::t("queue.remove")).clicked() {
                            action = Some(QueueAction::Remove(item.job_id));
                        }
                    }
                    QueueStatus::Failed | QueueStatus::Cancelled => {
                        if ui
                            .add(Button::new(RichText::new(i18n::t("common.retry")).strong()))
                            .clicked()
                        {
                            action = Some(QueueAction::Retry(item.job_id));
                        }
                        if ui.button(i18n::t("queue.remove")).clicked() {
                            action = Some(QueueAction::Remove(item.job_id));
                        }
                    }
                }

                if ui.button(i18n::t("queue.view_workshop")).clicked() {
                    action = Some(QueueAction::OpenWorkshop(item.workshop_id.clone()));
                }
                if ui.button(i18n::t("queue.copy_id")).clicked() {
                    action = Some(QueueAction::CopyId(item.workshop_id.clone()));
                }
            });
        });

        ui.add_space(8.0);
    }

    action
}
