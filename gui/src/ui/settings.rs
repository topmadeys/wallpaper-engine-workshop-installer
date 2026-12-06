//! Settings editor for the shared `config.toml`.

use std::path::Path;

use egui::{Button, Color32, Id, RichText, Stroke, TextEdit, Ui};

use crate::model::{FriendlyError, SettingsDraft, TestState, ThemePreference};
use crate::theme::Palette;
use crate::ui::widgets;

pub struct SettingsView<'a> {
    pub draft: &'a mut SettingsDraft,
    pub saved: &'a SettingsDraft,
    pub config_path: &'a Path,
    pub test_state: &'a TestState,
    pub show_password: &'a mut bool,
    pub theme_preference: &'a mut ThemePreference,
    pub config_error: Option<&'a FriendlyError>,
}

pub enum SettingsAction {
    Save,
    Test,
    Reload,
    Revert,
    OpenConfig,
    PickDepot,
    PickProjects,
    ForgetPassword,
}

pub fn show(ui: &mut Ui, view: SettingsView<'_>, palette: &Palette) -> Option<SettingsAction> {
    let mut action = None;
    let changed = !view.draft.matches(view.saved);

    if let Some(error) = view.config_error {
        widgets::error_callout(ui, error, palette);
        if let Some(hint) = &error.hint {
            ui.label(RichText::new(hint).size(11.5).color(palette.muted));
        }
        ui.add_space(8.0);
    }

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                widgets::section_heading(
                    ui,
                    "Installation paths",
                    "These are the same values the command-line tool reads from config.toml.",
                    palette,
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if changed {
                    widgets::badge(ui, "Unsaved changes", palette.warning);
                }
            });
        });

        let base = view.config_path.parent().unwrap_or_else(|| Path::new("."));

        ui.add_space(8.0);
        let depot_verified = if view.draft.depot_downloader_path.trim().is_empty() {
            None
        } else {
            let p = wallpaper_workshop_installer::config::resolve_path(
                base,
                &view.draft.depot_downloader_path,
            );
            Some(p.exists())
        };

        ui.horizontal(|ui| {
            widgets::field_label(
                ui,
                "DepotDownloaderMod executable",
                "Absolute path, or a path relative to the folder containing config.toml.",
                palette,
            );
            if let Some(verified) = depot_verified {
                widgets::path_verification_badge(ui, verified, "Verified", "Not found", palette);
            }
        });
        ui.horizontal(|ui| {
            let button_width = 108.0;
            let width = (ui.available_width() - button_width - 8.0).max(160.0);
            let _ = ui.add_sized(
                [width, 30.0],
                TextEdit::singleline(&mut view.draft.depot_downloader_path)
                    .id(Id::new("settings_depot_path"))
                    .hint_text("DepotDownloaderMod/DepotDownloaderMod.exe")
                    .desired_width(f32::INFINITY),
            );
            if ui
                .add_sized([button_width, 30.0], egui::Button::new("Select exe..."))
                .clicked()
            {
                action = Some(SettingsAction::PickDepot);
            }
        });

        ui.add_space(10.0);
        let projects_verified = if view.draft.myprojects_path.trim().is_empty() {
            None
        } else {
            let p = wallpaper_workshop_installer::config::resolve_path(
                base,
                &view.draft.myprojects_path,
            );
            Some(p.exists() && p.is_dir())
        };

        ui.horizontal(|ui| {
            widgets::field_label(
                ui,
                "Wallpaper Engine myprojects folder",
                "Usually <SteamLibrary>/steamapps/common/wallpaper_engine/projects/myprojects.",
                palette,
            );
            if let Some(verified) = projects_verified {
                widgets::path_verification_badge(
                    ui,
                    verified,
                    "Verified",
                    "Missing folder",
                    palette,
                );
            }
        });
        ui.horizontal(|ui| {
            let button_width = 124.0;
            let width = (ui.available_width() - button_width - 8.0).max(160.0);
            let _ = ui.add_sized(
                [width, 30.0],
                TextEdit::singleline(&mut view.draft.myprojects_path)
                    .id(Id::new("settings_projects_path"))
                    .hint_text(
                        "<SteamLibrary>/steamapps/common/wallpaper_engine/projects/myprojects",
                    )
                    .desired_width(f32::INFINITY),
            );
            if ui
                .add_sized([button_width, 30.0], egui::Button::new("Select folder..."))
                .clicked()
            {
                action = Some(SettingsAction::PickProjects);
            }
        });
    });

    ui.add_space(10.0);

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section_heading(
            ui,
            "Appearance",
            "Changes apply immediately and are remembered between launches.",
            palette,
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for option in [
                ThemePreference::System,
                ThemePreference::Light,
                ThemePreference::Dark,
            ] {
                ui.selectable_value(view.theme_preference, option, option.label());
            }
        });
        ui.label(
            RichText::new("System follows the Windows app theme.")
                .size(11.5)
                .color(palette.muted),
        );
    });

    ui.add_space(10.0);

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section_heading(
            ui,
            "Steam account",
            "Optional. Wallpaper Engine is a paid app, so an account that owns it is normally required.",
            palette,
        );

        ui.add_space(8.0);
        widgets::field_label(
            ui,
            "Username",
            "Leave empty for an anonymous session.",
            palette,
        );
        let _ = ui.add(
            TextEdit::singleline(&mut view.draft.username)
                .id(Id::new("settings_username"))
                .hint_text("Steam account name")
                .desired_width(f32::INFINITY),
        );

        ui.add_space(6.0);
        widgets::field_label(
            ui,
            "Password",
            "Saved in Windows Credential Manager. Leave empty to keep the stored password.",
            palette,
        );
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 82.0).max(160.0);
            let _ = ui.add_sized(
                [width, 30.0],
                TextEdit::singleline(&mut view.draft.password)
                    .id(Id::new("settings_password"))
                    .password(!*view.show_password)
                    .hint_text("Leave empty to keep it unset")
                    .desired_width(f32::INFINITY),
            );
            if ui
                .button(if *view.show_password { "Hide" } else { "Show" })
                .clicked()
            {
                *view.show_password = !*view.show_password;
            }
            if !view.draft.username.trim().is_empty()
                && ui
                    .button("Forget saved")
                    .on_hover_text("Remove the password stored in Windows Credential Manager")
                    .clicked()
            {
                action = Some(SettingsAction::ForgetPassword);
            }
        });

        if view.draft.username.trim().is_empty()
            && !view.draft.password.is_empty()
        {
            ui.label(
                RichText::new(
                    "A password without a username is rejected. Add a username or clear the password.",
                )
                .size(11.5)
                .color(palette.error),
            );
        }

        ui.label(
            RichText::new(
                "If Steam asks for a code, the GUI opens a Steam Guard dialog during the \
                 download. Set both a username and password; without a password it cannot \
                 answer the login prompt.",
            )
            .size(11.5)
            .color(palette.muted),
        );
    });

    ui.add_space(10.0);

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section_heading(
            ui,
            "Apply changes",
            "Saving validates both paths before writing the shared config file.",
            palette,
        );
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            let can_save = !view.draft.depot_downloader_path.trim().is_empty()
                && !view.draft.myprojects_path.trim().is_empty();
            let save = ui.add_enabled(
                can_save,
                Button::new(
                    RichText::new("Save settings")
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(palette.accent)
                .stroke(Stroke::NONE),
            );
            if save.clicked() {
                action = Some(SettingsAction::Save);
            }

            if ui.button("Test configuration").clicked() {
                action = Some(SettingsAction::Test);
            }

            if ui
                .add_enabled(changed, Button::new("Revert changes"))
                .clicked()
            {
                action = Some(SettingsAction::Revert);
            }

            if ui.button("Reload from disk").clicked() {
                action = Some(SettingsAction::Reload);
            }
        });

        match view.test_state {
            TestState::None => {}
            TestState::Ok(message) => {
                ui.add_space(4.0);
                widgets::callout(
                    ui,
                    palette.success,
                    "Configuration looks good",
                    message,
                    palette,
                );
            }
            TestState::Warning(message) => {
                ui.add_space(4.0);
                widgets::callout(ui, palette.warning, "Almost ready", message, palette);
            }
            TestState::Err(message) => {
                ui.add_space(4.0);
                widgets::callout(
                    ui,
                    palette.error,
                    "Configuration needs attention",
                    message,
                    palette,
                );
            }
        }
    });

    ui.add_space(10.0);

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section_heading(
            ui,
            "Shared configuration file",
            "The GUI and CLI use this exact file, so changes stay in sync.",
            palette,
        );
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(view.config_path.display().to_string())
                    .monospace()
                    .size(11.5)
                    .color(palette.muted),
            )
            .selectable(true)
            .wrap(),
        );
        if ui.button("Open config.toml").clicked() {
            action = Some(SettingsAction::OpenConfig);
        }
    });

    action
}
