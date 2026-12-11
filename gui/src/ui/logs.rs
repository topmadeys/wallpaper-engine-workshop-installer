//! Collapsible, color-coded, filterable activity log.

use std::collections::VecDeque;

use egui::{Align, Button, ComboBox, Layout, RichText, ScrollArea, Ui};

use crate::i18n;
use crate::model::{LogEntry, LogFilter};
use crate::theme::{log_color, Palette};
use crate::ui::widgets;

pub enum LogAction {
    Copy,
    Save,
    Clear,
    Hide,
}

pub fn show(
    ui: &mut Ui,
    logs: &VecDeque<LogEntry>,
    auto_scroll: &mut bool,
    filter: &mut LogFilter,
    palette: &Palette,
) -> Option<LogAction> {
    let mut action = None;
    let matching = logs
        .iter()
        .filter(|entry| filter.accepts(entry.level))
        .count();

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(i18n::t("logs.title"))
                .size(15.0)
                .strong()
                .color(palette.text),
        );
        if !logs.is_empty() {
            widgets::badge(ui, &logs.len().to_string(), palette.accent);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(i18n::t("logs.hide")).clicked() {
                action = Some(LogAction::Hide);
            }
            if ui
                .add_enabled(!logs.is_empty(), Button::new(i18n::t("common.clear")))
                .clicked()
            {
                action = Some(LogAction::Clear);
            }
            if ui
                .add_enabled(matching > 0, Button::new(i18n::t("common.copy_all")))
                .clicked()
            {
                action = Some(LogAction::Copy);
            }
            if ui
                .add_enabled(!logs.is_empty(), Button::new(i18n::t("logs.save")))
                .clicked()
            {
                action = Some(LogAction::Save);
            }

            ComboBox::from_id_salt("log_filter")
                .selected_text(filter.label())
                .show_ui(ui, |ui| {
                    for option in [LogFilter::All, LogFilter::Warning, LogFilter::Error] {
                        ui.selectable_value(filter, option, option.label());
                    }
                });

            ui.checkbox(auto_scroll, i18n::t("logs.auto_scroll"));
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
                    RichText::new(i18n::t("logs.empty"))
                        .size(12.0)
                        .color(palette.muted),
                );
                return;
            }

            const VISIBLE_ROWS: usize = 300;
            let visible: Vec<&LogEntry> = logs
                .iter()
                .rev()
                .filter(|entry| filter.accepts(entry.level))
                .take(VISIBLE_ROWS)
                .collect();

            if matching > visible.len() {
                let text = i18n::t("logs.showing_last")
                    .replacen("{}", &visible.len().to_string(), 1)
                    .replacen("{}", &matching.to_string(), 1);
                ui.label(RichText::new(text).size(11.0).color(palette.muted));
                ui.add_space(4.0);
            }

            for entry in visible.into_iter().rev() {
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
            RichText::new(i18n::t("logs.title"))
                .size(13.5)
                .strong()
                .color(palette.text),
        );
        if log_count > 0 {
            widgets::badge(ui, &log_count.to_string(), palette.accent);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(i18n::t("logs.show")).clicked() {
                show = true;
            }
        });
    });

    show
}
