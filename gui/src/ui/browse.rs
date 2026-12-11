//! Browse tab - Workshop browser control panel inside the egui app.

use std::collections::HashSet;

use egui::{Align, Button, Color32, Frame, Layout, Margin, RichText, Stroke, Vec2};

use crate::i18n;
use crate::model::HistoryEntry;
use crate::theme::Palette;
use crate::ui::widgets;

/// One captured workshop link, with whatever metadata has arrived.
pub struct BrowseEntry<'a> {
    pub id: &'a str,
    pub title: Option<&'a str>,
    pub preview: Option<&'a egui::TextureHandle>,
    /// A metadata fetch is still running.
    pub loading: bool,
}

/// Actions the Browse tab can emit back to the app.
#[derive(Debug)]
pub enum BrowseAction {
    /// Open the WebView2 browser window.
    OpenBrowser,
    /// Close the WebView2 browser window.
    CloseBrowser,
    /// Enqueue an intercepted workshop ID.
    Enqueue(String),
    /// Enqueue every captured ID.
    EnqueueAll,
    /// Enqueue the checked IDs.
    EnqueueSelected,
    /// Toggle one row's checkbox.
    ToggleSelect(String),
    /// Remove every captured ID from the list.
    ClearCaptured,
}

pub struct BrowseView<'a> {
    /// True when the browser OS window is currently alive.
    pub browser_open: bool,
    /// Captured IDs, newest last.
    pub entries: &'a [BrowseEntry<'a>],
    /// Rows currently checked for a bulk install.
    pub selected: &'a HashSet<String>,
    /// Recent install history for the installed-items quick-reference.
    pub history: &'a [HistoryEntry],
}

pub fn show(ui: &mut egui::Ui, view: BrowseView<'_>, palette: &Palette) -> Option<BrowseAction> {
    let mut action = None;

    // ── Hero card ────────────────────────────────────────────────
    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(i18n::t("browse.hero_title"))
                        .size(18.0)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::t("browse.hero_body"))
                            .size(12.5)
                            .color(palette.muted),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(i18n::t("browse.open_hint"))
                        .size(11.0)
                        .italics()
                        .color(palette.muted),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (label, color) = if view.browser_open {
                    (i18n::t("browse.close"), palette.muted)
                } else {
                    (i18n::t("browse.open"), palette.accent)
                };
                let button = Button::new(RichText::new(label).strong().color(Color32::WHITE))
                    .fill(color)
                    .corner_radius(8)
                    .min_size(Vec2::new(170.0, 38.0));
                if ui.add(button).clicked() {
                    action = Some(if view.browser_open {
                        BrowseAction::CloseBrowser
                    } else {
                        BrowseAction::OpenBrowser
                    });
                }
            });
        });
    });

    ui.add_space(10.0);

    // ── Captured links ───────────────────────────────────────────
    let title = format!(
        "{} ({})",
        i18n::t("browse.pending_title"),
        view.entries.len()
    );
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(14.0).strong().color(palette.text));

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if view.entries.is_empty() {
                return;
            }
            if ui
                .add(Button::new(i18n::t("browse.install_all")).corner_radius(8))
                .clicked()
            {
                action = Some(BrowseAction::EnqueueAll);
            }

            let checked = view
                .entries
                .iter()
                .filter(|entry| view.selected.contains(entry.id))
                .count();
            if checked > 0 {
                if ui
                    .add(
                        Button::new(format!(
                            "{} ({checked})",
                            i18n::t("browse.install_selected")
                        ))
                        .corner_radius(8),
                    )
                    .clicked()
                {
                    action = Some(BrowseAction::EnqueueSelected);
                }
                if ui.button(i18n::t("common.clear")).clicked() {
                    action = Some(BrowseAction::ClearCaptured);
                }
            }
        });
    });
    ui.add_space(6.0);

    if view.entries.is_empty() {
        widgets::empty_state(ui, palette, "", i18n::t("browse.none_pending"));
    } else {
        egui::ScrollArea::vertical()
            .id_salt("browse_captured")
            .max_height(320.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for entry in view.entries {
                    captured_row(ui, entry, view.selected, palette, &mut action);
                    ui.add_space(6.0);
                }
            });
    }

    ui.add_space(14.0);

    // ── Recent installs ──────────────────────────────────────────
    ui.label(
        RichText::new(i18n::t("browse.recent"))
            .size(14.0)
            .strong()
            .color(palette.text),
    );
    ui.add_space(6.0);

    let recent: Vec<_> = view.history.iter().rev().take(3).collect();
    if recent.is_empty() {
        ui.label(
            RichText::new("Nothing installed yet.")
                .size(12.0)
                .color(palette.muted),
        );
    } else {
        for item in recent {
            Frame::new()
                .fill(palette.card)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(10)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&item.title)
                                .size(12.5)
                                .strong()
                                .color(palette.text),
                        );
                        ui.label(
                            RichText::new(format!("#{}", item.workshop_id))
                                .size(11.5)
                                .color(palette.muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (label, color) = if item.installed {
                                (i18n::t("history.filter.installed"), palette.success)
                            } else {
                                (i18n::t("history.filter.failed"), palette.error)
                            };
                            widgets::badge(ui, label, color);
                        });
                    });
                });
            ui.add_space(3.0);
        }
    }

    action
}

fn captured_row(
    ui: &mut egui::Ui,
    entry: &BrowseEntry<'_>,
    selected: &HashSet<String>,
    palette: &Palette,
    action: &mut Option<BrowseAction>,
) {
    Frame::new()
        .fill(palette.card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let mut checked = selected.contains(entry.id);
                if ui.checkbox(&mut checked, "").changed() {
                    *action = Some(BrowseAction::ToggleSelect(entry.id.to_string()));
                }

                match entry.preview {
                    Some(texture) => {
                        ui.add(
                            egui::Image::new(texture)
                                .fit_to_exact_size(Vec2::splat(54.0))
                                .corner_radius(6),
                        );
                    }
                    None => {
                        placeholder(ui, palette);
                    }
                }

                ui.add_space(4.0);
                ui.vertical(|ui| {
                    let label = entry.title.unwrap_or(entry.id);
                    ui.label(RichText::new(label).size(13.0).strong().color(palette.text));
                    let detail = if entry.loading {
                        i18n::t("browse.loading_meta").to_string()
                    } else {
                        format!("#{}", entry.id)
                    };
                    ui.label(RichText::new(detail).size(11.0).color(palette.muted));
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(Button::new(i18n::t("queue.add")).corner_radius(7))
                        .clicked()
                    {
                        *action = Some(BrowseAction::Enqueue(entry.id.to_string()));
                    }
                });
            });
        });
}

fn placeholder(ui: &mut egui::Ui, palette: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(54.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(6), palette.input);
}
