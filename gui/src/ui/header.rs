//! Application header with theme and shortcut actions.

use std::path::Path;

use egui::{Align, Color32, Frame, Layout, Margin, RichText, Ui};

use crate::model::ThemeMode;
use crate::theme::Palette;
use crate::ui::widgets;

pub struct HeaderState<'a> {
    pub theme: ThemeMode,
    pub theme_follows_system: bool,
    pub active_jobs: usize,
    pub log_visible: bool,
    pub myprojects: Option<&'a Path>,
}

pub enum HeaderAction {
    ToggleTheme,
    ToggleLogs,
    OpenSettings,
    OpenMyProjects,
}

pub fn show(ui: &mut Ui, state: HeaderState<'_>, palette: &Palette) -> Option<HeaderAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        Frame::new()
            .fill(palette.accent)
            .corner_radius(10)
            .inner_margin(Margin::symmetric(11, 7))
            .show(ui, |ui| {
                ui.label(RichText::new("W").size(19.0).strong().color(Color32::WHITE));
            });

        ui.add_space(2.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Wallpaper Workshop")
                    .size(18.0)
                    .strong()
                    .color(palette.text),
            );
            ui.label(
                RichText::new("Steam Workshop for Wallpaper Engine")
                    .size(11.5)
                    .color(palette.muted),
            );
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Settings").clicked() {
                action = Some(HeaderAction::OpenSettings);
            }

            if ui
                .button(if state.log_visible {
                    "Hide activity"
                } else {
                    "Show activity"
                })
                .clicked()
            {
                action = Some(HeaderAction::ToggleLogs);
            }

            let open_projects = ui
                .add_enabled(
                    state.myprojects.is_some(),
                    egui::Button::new("Open myprojects"),
                )
                .on_hover_text(match state.myprojects {
                    Some(path) => path.display().to_string(),
                    None => "Set a valid myprojects path in Settings first.".to_string(),
                });
            if open_projects.clicked() {
                action = Some(HeaderAction::OpenMyProjects);
            }

            let target_theme = state.theme.toggled();
            let hover = if state.theme_follows_system {
                "Following the Windows app theme. Click to use a fixed mode, or choose System in Settings."
            } else {
                "Switch between the dark and light palette"
            };
            if ui
                .button(format!("{} mode", target_theme.label()))
                .on_hover_text(hover)
                .clicked()
            {
                action = Some(HeaderAction::ToggleTheme);
            }

            if state.active_jobs > 0 {
                widgets::badge(ui, &format!("{} active", state.active_jobs), palette.accent);
            }
        });
    });

    action
}
