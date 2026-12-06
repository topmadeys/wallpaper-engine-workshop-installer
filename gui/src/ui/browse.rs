//! Browse tab - Workshop browser control panel inside the egui app.

use egui::{Align, Button, Color32, Frame, Layout, Margin, RichText, Stroke, Vec2};

use crate::model::HistoryEntry;
use crate::theme::Palette;
use crate::ui::widgets;

/// Actions the Browse tab can emit back to the app.
#[derive(Debug)]
pub enum BrowseAction {
    /// Open the WebView2 browser window.
    OpenBrowser,
    /// Close the WebView2 browser window.
    CloseBrowser,
    /// Enqueue an intercepted workshop ID.
    Enqueue(String),
}

pub struct BrowseView<'a> {
    /// True when the browser OS window is currently alive.
    pub browser_open: bool,
    /// IDs intercepted since the last frame that have not been enqueued yet.
    pub pending_ids: &'a [String],
    /// Recent install history for the installed-items quick-reference.
    pub history: &'a [HistoryEntry],
}

pub fn show(ui: &mut egui::Ui, view: BrowseView<'_>, palette: &Palette) -> Option<BrowseAction> {
    let mut action = None;

    // ── Hero card ──────────────────────────────────────────────────────────
    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Workshop Browser")
                    .size(15.0)
                    .strong()
                    .color(palette.text),
            );
            if view.browser_open {
                widgets::badge(ui, "Live", palette.success);
            }
        });

        ui.label(
            RichText::new(
                "Opens the Steam Workshop for Wallpaper Engine inside a \
                 WebView2 window. Click any wallpaper to queue it instantly - \
                 no copy-paste needed.",
            )
            .size(11.5)
            .color(palette.muted),
        );

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if view.browser_open {
                let close_btn = ui.add(
                    Button::new(RichText::new("Close Browser").strong().color(palette.text))
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .min_size(Vec2::new(140.0, 32.0)),
                );
                if close_btn.clicked() {
                    action = Some(BrowseAction::CloseBrowser);
                }
            } else {
                let open_btn = ui.add(
                    Button::new(
                        RichText::new("Open Workshop Browser")
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(palette.accent)
                    .stroke(Stroke::NONE)
                    .min_size(Vec2::new(200.0, 32.0)),
                );
                if open_btn.clicked() {
                    action = Some(BrowseAction::OpenBrowser);
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new("Requires WebView2 (pre-installed on Win 10/11)")
                        .size(10.5)
                        .color(palette.muted),
                );
            });
        });
    });

    ui.add_space(10.0);

    // ── Intercepted IDs ───────────────────────────────────────────────────
    if !view.pending_ids.is_empty() {
        ui.label(
            RichText::new("Ready to install")
                .size(13.0)
                .strong()
                .color(palette.text),
        );
        ui.add_space(4.0);

        for id in view.pending_ids {
            Frame::new()
                .fill(palette.card)
                .stroke(Stroke::new(1.0_f32, palette.success.gamma_multiply(0.5)))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        widgets::badge(ui, "Workshop", palette.accent);
                        ui.label(
                            RichText::new(format!("#{id}"))
                                .size(13.0)
                                .color(palette.text),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let btn = ui.add(
                                Button::new(
                                    RichText::new("Install").strong().color(Color32::WHITE),
                                )
                                .fill(palette.accent)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(80.0, 26.0)),
                            );
                            if btn.clicked() {
                                action = Some(BrowseAction::Enqueue(id.clone()));
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }

        ui.add_space(6.0);
    }

    // ── How-to hint ───────────────────────────────────────────────────────
    if !view.browser_open && view.pending_ids.is_empty() {
        Frame::new()
            .fill(palette.panel)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("How it works")
                        .size(12.5)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(4.0);
                for step in [
                    "1. Click \"Open Workshop Browser\" above.",
                    "2. Browse or search for a wallpaper in the new window.",
                    "3. Click any wallpaper's title or thumbnail.",
                    "4. The ID appears here automatically - click Install.",
                    "5. Download starts in the Queue tab.",
                ] {
                    ui.label(RichText::new(step).size(11.5).color(palette.muted));
                }
            });
    }

    // ── Recently installed reference ──────────────────────────────────────
    let recent_installed: Vec<_> = view
        .history
        .iter()
        .filter(|e| e.installed)
        .rev()
        .take(3)
        .collect();

    if !recent_installed.is_empty() {
        ui.add_space(10.0);
        ui.label(
            RichText::new("Recently installed")
                .size(13.0)
                .strong()
                .color(palette.text),
        );
        ui.add_space(4.0);

        for item in recent_installed {
            Frame::new()
                .fill(palette.card)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        widgets::badge(ui, "Installed", palette.success);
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
                    });
                });
            ui.add_space(3.0);
        }
    }

    action
}
