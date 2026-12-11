//! Application header with theme and shortcut actions.

use std::path::Path;

use egui::{Align, Layout, RichText, Ui};

use crate::i18n;
use crate::model::ThemeMode;
use crate::theme::Palette;
use crate::ui::widgets;

pub struct HeaderState<'a> {
    pub theme: ThemeMode,
    pub theme_follows_system: bool,
    pub active_jobs: usize,
    pub log_visible: bool,
    pub myprojects: Option<&'a Path>,
    pub logo: &'a egui::TextureHandle,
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
        ui.add(
            egui::Image::from_texture(state.logo)
                .fit_to_exact_size(egui::Vec2::splat(34.0))
                .corner_radius(9),
        );

        ui.add_space(8.0);
        ui.label(
            RichText::new("Wallpaper Workshop")
                .size(18.0)
                .strong()
                .color(palette.text),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(i18n::t("header.settings")).clicked() {
                action = Some(HeaderAction::OpenSettings);
            }

            if ui
                .button(if state.log_visible {
                    i18n::t("header.hide_activity")
                } else {
                    i18n::t("header.show_activity")
                })
                .clicked()
            {
                action = Some(HeaderAction::ToggleLogs);
            }

            let open_projects = ui
                .add_enabled(
                    state.myprojects.is_some(),
                    egui::Button::new(i18n::t("header.open_projects")),
                )
                .on_hover_text(match state.myprojects {
                    Some(path) => path.display().to_string(),
                    None => "Set a valid myprojects path in Settings first.".to_string(),
                });
            if open_projects.clicked() {
                action = Some(HeaderAction::OpenMyProjects);
            }

            let target_theme = state.theme.toggled();
            let theme_label = match target_theme {
                ThemeMode::Dark => i18n::t("header.theme_dark"),
                ThemeMode::Light => i18n::t("header.theme_light"),
            };
            let hover = if state.theme_follows_system {
                "Following the Windows app theme. Click to use a fixed mode, or choose System in Settings."
            } else {
                "Switch between the dark and light palette"
            };
            if ui
                .button(theme_label)
                .on_hover_text(hover)
                .clicked()
            {
                action = Some(HeaderAction::ToggleTheme);
            }

            if state.active_jobs > 0 {
                let text = i18n::t("header.active").replace("{}", &state.active_jobs.to_string());
                widgets::badge(ui, &text, palette.accent);
            }
        });
    });

    action
}
