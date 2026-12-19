//! Installed tab - searchable, sortable grid of wallpapers in myprojects.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{
    Align, Button, Color32, ComboBox, CornerRadius, FontId, Frame, Label, Layout, Margin, RichText,
    Sense, Stroke, TextEdit, Ui, Vec2,
};

use crate::i18n;
use crate::installed::{self, InstalledItem};
use crate::model::format_size;
use crate::theme::Palette;
use crate::ui::widgets;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstalledSort {
    Newest,
    Name,
    Size,
}

impl InstalledSort {
    pub fn label(self) -> &'static str {
        match self {
            Self::Newest => i18n::t("common.newest"),
            Self::Name => i18n::t("common.name"),
            Self::Size => i18n::t("common.size"),
        }
    }

    fn apply(self, items: &mut [InstalledItem]) {
        match self {
            Self::Newest => items.sort_by(|left, right| right.modified.cmp(&left.modified)),
            Self::Name => {
                items.sort_by_key(|item| item.title.to_lowercase());
            }
            Self::Size => items.sort_by(|left, right| right.size_bytes.cmp(&left.size_bytes)),
        }
    }
}

pub enum InstalledAction {
    OpenFolder(PathBuf),
    OpenRoot,
    Delete(PathBuf),
    OpenWorkshop(String),
    Refresh,
}

pub struct InstalledView<'a> {
    pub items: &'a [InstalledItem],
    pub previews: &'a mut HashMap<PathBuf, Option<egui::TextureHandle>>,
    pub error: Option<&'a str>,
    pub root: Option<&'a Path>,
    pub search: &'a mut String,
    pub sort: &'a mut InstalledSort,
}

pub fn show(ui: &mut Ui, view: InstalledView<'_>, palette: &Palette) -> Option<InstalledAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(i18n::t("installed.title"))
                .size(15.0)
                .strong()
                .color(palette.text),
        );
        widgets::badge(ui, &view.items.len().to_string(), palette.accent);

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(i18n::t("installed.refresh")).clicked() {
                action = Some(InstalledAction::Refresh);
            }
            if view.root.is_some() && ui.button(i18n::t("installed.open_root")).clicked() {
                action = Some(InstalledAction::OpenRoot);
            }
        });
    });

    if let Some(root) = view.root {
        ui.label(
            RichText::new(root.display().to_string())
                .size(11.5)
                .color(palette.muted),
        );
    }

    ui.add_space(6.0);

    if !view.items.is_empty() {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(view.search)
                    .hint_text(i18n::t("installed.search_hint"))
                    .desired_width(240.0),
            );
            ComboBox::from_id_salt("installed_sort")
                .selected_text(view.sort.label())
                .show_ui(ui, |ui| {
                    for option in [
                        InstalledSort::Newest,
                        InstalledSort::Name,
                        InstalledSort::Size,
                    ] {
                        ui.selectable_value(view.sort, option, option.label());
                    }
                });
        });
    }

    if let Some(error) = view.error {
        widgets::callout(
            ui,
            palette.error,
            "Could not read myprojects",
            error,
            palette,
        );
        ui.add_space(8.0);
    }

    if view.items.is_empty() {
        if view.error.is_none() {
            widgets::empty_state(
                ui,
                palette,
                i18n::t("installed.empty_title"),
                i18n::t("installed.empty_body"),
            );
        }
        return action;
    }

    let query = view.search.trim().to_lowercase();
    let mut visible: Vec<InstalledItem> = view
        .items
        .iter()
        .filter(|item| {
            query.is_empty()
                || item.title.to_lowercase().contains(&query)
                || item
                    .workshop_id
                    .as_deref()
                    .is_some_and(|id| id.contains(&query))
        })
        .cloned()
        .collect();

    if visible.is_empty() {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(i18n::t("installed.no_match"))
                    .size(13.0)
                    .color(palette.muted),
            );
        });
        return action;
    }

    view.sort.apply(&mut visible);

    // Decode only a few new previews per frame. A large library then opens
    // quickly instead of freezing while every image is loaded at once.
    let mut preview_budget = 4_usize;

    egui::ScrollArea::vertical()
        .id_salt("installed_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Fit whole cards to the pane instead of a fixed 184 px tile. The
            // reserved 14 px covers the floating scrollbar; without it the
            // rightmost card sits partly under the bar on a narrow window.
            const GAP: f32 = 12.0;
            // Card frame: 10 px inner margin on both sides plus a 1 px stroke
            // that egui adds outside the requested width.
            const CARD_PADDING: f32 = 22.0;
            const MIN_IMAGE: f32 = 96.0;
            const MAX_IMAGE: f32 = 184.0;
            const MIN_CARD: f32 = 148.0;

            // Cards must be wide enough for their button row, otherwise the
            // three buttons wrap on Workshop cards. The widest row decides.
            let min_card = visible
                .iter()
                .map(|item| action_row_width(ui, item) + CARD_PADDING)
                .fold(MIN_CARD, f32::max);

            let available = (ui.available_width() - 14.0).max(min_card);
            let columns =
                (((available + GAP) / (min_card + GAP)).floor() as usize).clamp(1, visible.len());
            // A long translation can push the row past MAX_IMAGE; the card grows
            // rather than wrapping the buttons.
            let max_image = MAX_IMAGE.max(min_card - CARD_PADDING);
            let image_width = ((available - GAP * (columns - 1) as f32) / columns as f32
                - CARD_PADDING)
                .clamp(MIN_IMAGE, max_image);

            for row in visible.chunks(columns) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for item in row {
                        if let Some(item_action) = tile(
                            ui,
                            item,
                            view.previews,
                            &mut preview_budget,
                            image_width,
                            palette,
                        ) {
                            action = Some(item_action);
                        }
                    }
                });
                ui.add_space(GAP);
            }
        });

    action
}

// Card action buttons. The sizes are shared with the grid so a card is never
// narrower than its button row.
const ACTION_TEXT_SIZE: f32 = 11.0;
const ACTION_MIN_WIDTH: f32 = 46.0;
const ACTION_GAP: f32 = 4.0;

fn tile(
    ui: &mut Ui,
    item: &InstalledItem,
    previews: &mut HashMap<PathBuf, Option<egui::TextureHandle>>,
    preview_budget: &mut usize,
    tile_width: f32,
    palette: &Palette,
) -> Option<InstalledAction> {
    let mut action = None;

    Frame::new()
        .fill(palette.card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(tile_width);
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);

                if !previews.contains_key(&item.path) && *preview_budget > 0 {
                    *preview_budget -= 1;
                    let loaded = item
                        .preview
                        .as_deref()
                        .and_then(|preview| installed::load_preview_texture(ui.ctx(), preview));
                    previews.insert(item.path.clone(), loaded);
                }

                match previews.get(&item.path).and_then(|entry| entry.as_ref()) {
                    Some(texture) => {
                        ui.add(
                            egui::Image::new(texture)
                                .fit_to_exact_size(Vec2::splat(tile_width))
                                .corner_radius(12),
                        );
                    }
                    None => {
                        placeholder(ui, item, palette, tile_width);
                    }
                }

                ui.add_space(7.0);
                ui.add(
                    Label::new(
                        RichText::new(&item.title)
                            .size(13.0)
                            .strong()
                            .color(palette.text),
                    )
                    .wrap(),
                );

                let mut subtitle = match &item.workshop_id {
                    Some(id) => format!("#{id}"),
                    None => "Local project".to_string(),
                };
                if item.size_bytes > 0 {
                    subtitle.push_str(" · ");
                    subtitle.push_str(&format_size(item.size_bytes));
                }
                ui.label(RichText::new(subtitle).size(11.0).color(palette.muted));
                ui.add_space(5.0);

                // One row, flush left, never wrapped. The grid keeps cards wide
                // enough for three buttons, measured with the same padding.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(ACTION_GAP, ACTION_GAP);

                    if small_button(ui, i18n::t("installed.open"), false, palette).clicked() {
                        action = Some(InstalledAction::OpenFolder(item.path.clone()));
                    }

                    if let Some(id) = &item.workshop_id {
                        if small_button(ui, i18n::t("installed.workshop"), false, palette).clicked()
                        {
                            action = Some(InstalledAction::OpenWorkshop(id.clone()));
                        }
                    }

                    if small_button(ui, i18n::t("installed.delete"), true, palette).clicked() {
                        // The app asks for confirmation before removing anything.
                        action = Some(InstalledAction::Delete(item.path.clone()));
                    }
                });
            });
        });

    action
}

fn small_button(ui: &mut Ui, text: &str, danger: bool, palette: &Palette) -> egui::Response {
    let color = if danger { palette.error } else { palette.text };
    let response = ui.add(
        Button::new(RichText::new(text).size(ACTION_TEXT_SIZE).color(color))
            .fill(palette.input)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .min_size(Vec2::new(ACTION_MIN_WIDTH, 24.0)),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Width the card's action row needs: every button is its text plus the
/// button padding, floored at the minimum width, with a small gap between.
fn action_row_width(ui: &Ui, item: &InstalledItem) -> f32 {
    let mut texts = vec![i18n::t("installed.open")];
    if item.workshop_id.is_some() {
        texts.push(i18n::t("installed.workshop"));
    }
    texts.push(i18n::t("installed.delete"));

    let font = FontId::proportional(ACTION_TEXT_SIZE);
    let pad_x = ui.spacing().button_padding.x;
    let widths = texts.iter().map(|text| {
        let galley = ui
            .fonts(|fonts| fonts.layout_no_wrap((*text).to_owned(), font.clone(), Color32::WHITE));
        (galley.size().x + 2.0 * pad_x).max(ACTION_MIN_WIDTH)
    });
    widths.sum::<f32>() + ACTION_GAP * (texts.len() - 1) as f32
}

fn placeholder(ui: &mut Ui, item: &InstalledItem, palette: &Palette, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(12), palette.input);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );

    let initial = item
        .title
        .chars()
        .find(|character| !character.is_whitespace())
        .unwrap_or('W')
        .to_uppercase()
        .to_string();
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        egui::FontId::proportional(52.0),
        palette.muted,
    );
}
