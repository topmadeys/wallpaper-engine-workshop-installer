//! Collapsible, color-coded activity log.

use std::collections::VecDeque;

use egui::{Align, Button, Layout, RichText, ScrollArea, Ui};

use crate::model::LogEntry;
use crate::theme::{log_color, Palette};
use crate::ui::widgets;

pub enum LogAction {
    Copy,
    Clear,
    Hide,
}

pub fn show(
    ui: &mut Ui,
    logs: &VecDeque<LogEntry>,
    auto_scroll: &mut bool,
    palette: &Palette,
) -> Option<LogAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Activity")
                .size(15.0)
                .strong()
                .color(palette.text),
        );
        if !logs.is_empty() {
            widgets::badge(ui, &logs.len().to_string(), palette.accent);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Hide").clicked() {
                action = Some(LogAction::Hide);
            }
            if ui
                .add_enabled(!logs.is_empty(), Button::new("Clear"))
                .clicked()
            {
                action = Some(LogAction::Clear);
            }
            if ui
                .add_enabled(!logs.is_empty(), Button::new("Copy"))
                .clicked()
            {
                action = Some(LogAction::Copy);
            }
            ui.checkbox(auto_scroll, "Auto-scroll");
        });
    });

    ScrollArea::vertical()
        .id_salt("activity_log_scroll")
        .auto_shrink([false, false])
        .stick_to_bottom(*auto_scroll)
        .show(ui, |ui| {
            if logs.is_empty() {
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Downloader output will appear here.")
                        .size(12.0)
                        .color(palette.muted),
                );
                return;
            }

            const VISIBLE_ROWS: usize = 300;
            let skipped = logs.len().saturating_sub(VISIBLE_ROWS);
            if skipped > 0 {
                ui.label(
                    RichText::new(format!(
                        "Showing the last {VISIBLE_ROWS} of {} log lines.",
                        logs.len()
                    ))
                    .size(11.0)
                    .color(palette.muted),
                );
                ui.add_space(4.0);
            }

            for entry in logs.iter().skip(skipped) {
                ui.horizontal_wrapped(|ui| {
                    widgets::level_badge(ui, entry.level, palette);
                    ui.label(
                        RichText::new(format!("{:<14}", entry.source))
                            .monospace()
                            .size(10.5)
                            .color(palette.muted),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(entry.message.as_str())
                                .monospace()
                                .size(11.5)
                                .color(log_color(entry.level, palette)),
                        )
                        .wrap(),
                    );
                });
            }
        });

    action
}

/// Compact bar shown when the activity panel is collapsed.
pub fn show_collapsed(ui: &mut Ui, log_count: usize, palette: &Palette) -> bool {
    let mut show = false;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Activity")
                .size(13.5)
                .strong()
                .color(palette.text),
        );
        if log_count > 0 {
            widgets::badge(ui, &log_count.to_string(), palette.accent);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Show activity").clicked() {
                show = true;
            }
        });
    });

    show
}
