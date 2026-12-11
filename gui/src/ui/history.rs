//! Searchable install history with thumbnails and day headers.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::{Align, Button, ComboBox, Id, Layout, RichText, TextEdit, Ui};

use crate::i18n;
use crate::installed;
use crate::model::{
    day_label, now_unix_seconds, relative_time, single_line, truncate_chars, HistoryEntry,
    HistoryFilter,
};
use crate::theme::Palette;
use crate::ui::widgets;

pub struct HistoryView<'a> {
    pub entries: &'a [HistoryEntry],
    pub search: &'a mut String,
    pub filter: &'a mut HistoryFilter,
    pub previews: &'a mut HashMap<PathBuf, Option<egui::TextureHandle>>,
}

pub enum HistoryAction {
    OpenFolder(PathBuf),
    Retry(String),
    Clear,
    OpenWorkshop(String),
    CopyId(String),
}

pub fn show(ui: &mut Ui, view: HistoryView<'_>, palette: &Palette) -> Option<HistoryAction> {
    let mut action = None;

    let total_count = view.entries.len();
    let installed_count = view.entries.iter().filter(|entry| entry.installed).count();
    let failed_count = total_count.saturating_sub(installed_count);

    ui.horizontal(|ui| {
        let has_search = !view.search.is_empty();
        let clear_width = if has_search { 52.0 } else { 0.0 };
        let width = (ui.available_width() - 330.0 - clear_width).max(160.0);
        let _ = ui.add_sized(
            [width, 30.0],
            TextEdit::singleline(view.search)
                .id(Id::new("history_search"))
                .hint_text(i18n::t("history.search_hint")),
        );

        if has_search && ui.button(i18n::t("common.clear")).clicked() {
            view.search.clear();
        }

        ComboBox::from_id_salt("history_filter")
            .width(135.0)
            .selected_text(match *view.filter {
                HistoryFilter::All => format!("{} ({total_count})", i18n::t("common.all")),
                HistoryFilter::Installed => {
                    format!(
                        "{} ({installed_count})",
                        i18n::t("history.filter.installed")
                    )
                }
                HistoryFilter::Failed => {
                    format!("{} ({failed_count})", i18n::t("history.filter.failed"))
                }
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut *view.filter,
                    HistoryFilter::All,
                    format!("{} ({total_count})", i18n::t("common.all")),
                );
                ui.selectable_value(
                    &mut *view.filter,
                    HistoryFilter::Installed,
                    format!(
                        "{} ({installed_count})",
                        i18n::t("history.filter.installed")
                    ),
                );
                ui.selectable_value(
                    &mut *view.filter,
                    HistoryFilter::Failed,
                    format!("{} ({failed_count})", i18n::t("history.filter.failed")),
                );
            });

        if ui
            .add_enabled(
                !view.entries.is_empty(),
                Button::new(i18n::t("history.clear")),
            )
            .clicked()
        {
            action = Some(HistoryAction::Clear);
        }
    });

    if view.entries.is_empty() {
        widgets::empty_state(
            ui,
            palette,
            i18n::t("history.empty_title"),
            i18n::t("history.empty_body"),
        );
        return action;
    }

    let needle = view.search.trim().to_lowercase();
    let filter = *view.filter;
    let filtered: Vec<&HistoryEntry> = view
        .entries
        .iter()
        .rev()
        .filter(|entry| {
            let filter_matches = match filter {
                HistoryFilter::All => true,
                HistoryFilter::Installed => entry.installed,
                HistoryFilter::Failed => !entry.installed,
            };
            if !filter_matches {
                return false;
            }
            if needle.is_empty() {
                return true;
            }

            entry.workshop_id.contains(&needle)
                || entry.title.to_lowercase().contains(&needle)
                || entry
                    .message
                    .as_deref()
                    .map(|message| message.to_lowercase().contains(&needle))
                    .unwrap_or(false)
        })
        .collect();

    // Old entries stay searchable, but rendering all 500 cards every frame
    // makes the tab crawl. Only the newest matches are laid out.
    const MAX_RENDERED: usize = 100;
    let total_filtered = filtered.len();
    let filtered: Vec<&HistoryEntry> = filtered.into_iter().take(MAX_RENDERED).collect();

    let count_text = if total_filtered > MAX_RENDERED {
        i18n::t("history.showing_last")
            .replacen("{}", &MAX_RENDERED.to_string(), 1)
            .replacen("{}", &total_filtered.to_string(), 1)
    } else {
        i18n::t("history.count").replace("{}", &total_filtered.to_string())
    };
    ui.label(RichText::new(count_text).size(11.5).color(palette.muted));

    if filtered.is_empty() {
        widgets::empty_state(
            ui,
            palette,
            i18n::t("history.no_match_title"),
            i18n::t("history.no_match_body"),
        );
        return action;
    }

    let now = now_unix_seconds();
    let mut current_day = String::new();
    let mut preview_budget = 3_usize;

    for entry in filtered {
        let day = day_label(entry.finished_at, now);
        if day != current_day {
            current_day = day.clone();
            ui.add_space(6.0);
            ui.label(RichText::new(day).size(12.0).strong().color(palette.muted));
        }

        widgets::card_frame(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal(|ui| {
                if entry.installed {
                    if let Some(target) = &entry.target {
                        if !view.previews.contains_key(target) && preview_budget > 0 {
                            preview_budget -= 1;
                            let loaded = installed::preview_for_folder(target).as_deref().and_then(
                                |preview| installed::load_preview_texture(ui.ctx(), preview),
                            );
                            view.previews.insert(target.clone(), loaded);
                        }

                        if let Some(texture) =
                            view.previews.get(target).and_then(|entry| entry.as_ref())
                        {
                            ui.add(
                                egui::Image::new(texture)
                                    .fit_to_exact_size(egui::Vec2::splat(52.0))
                                    .corner_radius(8),
                            );
                            ui.add_space(4.0);
                        }
                    }
                }

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let title = if entry.title.trim().is_empty() {
                            "Workshop item"
                        } else {
                            entry.title.as_str()
                        };
                        ui.label(RichText::new(title).size(14.5).strong().color(palette.text));
                        if entry.installed {
                            widgets::badge(
                                ui,
                                i18n::t("history.filter.installed"),
                                palette.success,
                            );
                        } else {
                            widgets::badge(ui, i18n::t("history.filter.failed"), palette.error);
                        }
                    });

                    ui.horizontal(|ui| {
                        let id_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(format!("#{}", entry.workshop_id))
                                        .monospace()
                                        .size(11.0)
                                        .color(palette.accent),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .on_hover_text("Click to copy Workshop ID");
                        if id_resp.clicked() {
                            action = Some(HistoryAction::CopyId(entry.workshop_id.clone()));
                        }

                        ui.label(
                            RichText::new(format!("- {}", relative_time(entry.finished_at)))
                                .size(11.0)
                                .color(palette.muted),
                        );
                    });
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(i18n::t("common.retry")).clicked() {
                        action = Some(HistoryAction::Retry(entry.workshop_id.clone()));
                    }
                    if entry.target.is_some() && ui.button(i18n::t("common.open_folder")).clicked()
                    {
                        if let Some(target) = &entry.target {
                            action = Some(HistoryAction::OpenFolder(target.clone()));
                        }
                    }
                    if ui.button(i18n::t("queue.view_workshop")).clicked() {
                        action = Some(HistoryAction::OpenWorkshop(entry.workshop_id.clone()));
                    }
                });
            });

            if !entry.installed {
                if let Some(message) = &entry.message {
                    ui.add_space(3.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(truncate_chars(&single_line(message), 220))
                                .size(11.5)
                                .color(palette.muted),
                        )
                        .wrap(),
                    );
                }
            }
        });

        ui.add_space(8.0);
    }

    action
}
