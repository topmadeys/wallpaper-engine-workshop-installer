//! Settings editor for the shared `config.toml`.

use std::path::Path;

use egui::{Button, Color32, Id, RichText, Stroke, TextEdit, Ui};
use wallpaper_workshop_installer::config;

use crate::health::{HealthFix, HealthReport};
use crate::i18n::{self, Language};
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
    pub language: &'a mut Language,
    pub health: Option<&'a HealthReport>,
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
    RevealDepot,
    RevealProjects,
    ForgetPassword,
    RecheckHealth,
    InstallDotnet,
    InstallWebview2,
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

    let base = view.config_path.parent().unwrap_or_else(|| Path::new("."));

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            widgets::section_heading(
                ui,
                i18n::t("settings.paths_title"),
                i18n::t("settings.paths_subtitle"),
                palette,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if changed {
                    widgets::badge(ui, "Unsaved changes", palette.warning);
                }
            });
        });

        ui.add_space(8.0);
        let depot_path = config::resolve_path(base, view.draft.depot_downloader_path.trim());
        let depot_state = if view.draft.depot_downloader_path.trim().is_empty() {
            None
        } else {
            Some(depot_path.is_file())
        };

        ui.horizontal(|ui| {
            widgets::field_label(
                ui,
                i18n::t("settings.depot_label"),
                i18n::t("settings.depot_hint"),
                palette,
            );
            if let Some(verified) = depot_state {
                widgets::path_verification_badge(ui, verified, "Verified", "Not found", palette);
            }
        });
        ui.horizontal(|ui| {
            let button_width = 108.0;
            let reveal_width = if depot_state == Some(true) { 72.0 } else { 0.0 };
            let width = (ui.available_width() - button_width - reveal_width - 12.0).max(160.0);
            let _ = ui.add_sized(
                [width, 30.0],
                TextEdit::singleline(&mut view.draft.depot_downloader_path)
                    .id(Id::new("settings_depot_path"))
                    .hint_text("DepotDownloaderMod/DepotDownloaderMod.exe")
                    .desired_width(f32::INFINITY),
            );
            if ui
                .add_sized(
                    [button_width, 30.0],
                    egui::Button::new(i18n::t("common.select_exe")),
                )
                .clicked()
            {
                action = Some(SettingsAction::PickDepot);
            }
            if depot_state == Some(true)
                && ui
                    .add_sized(
                        [reveal_width, 30.0],
                        egui::Button::new(i18n::t("common.reveal")),
                    )
                    .clicked()
            {
                action = Some(SettingsAction::RevealDepot);
            }
        });
        if depot_state == Some(false) {
            ui.label(
                RichText::new(format!("`{}` was not found", depot_path.display()))
                    .size(11.0)
                    .color(palette.error),
            );
        }

        ui.add_space(10.0);
        let projects_path = config::resolve_path(base, view.draft.myprojects_path.trim());
        let projects_state = if view.draft.myprojects_path.trim().is_empty() {
            None
        } else {
            Some(projects_path.is_dir())
        };

        ui.horizontal(|ui| {
            widgets::field_label(
                ui,
                i18n::t("settings.projects_label"),
                i18n::t("settings.projects_hint"),
                palette,
            );
            if let Some(verified) = projects_state {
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
            let reveal_width = if projects_state == Some(true) {
                72.0
            } else {
                0.0
            };
            let width = (ui.available_width() - button_width - reveal_width - 12.0).max(160.0);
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
                .add_sized(
                    [button_width, 30.0],
                    egui::Button::new(i18n::t("common.select_folder")),
                )
                .clicked()
            {
                action = Some(SettingsAction::PickProjects);
            }
            if projects_state == Some(true)
                && ui
                    .add_sized(
                        [reveal_width, 30.0],
                        egui::Button::new(i18n::t("common.reveal")),
                    )
                    .clicked()
            {
                action = Some(SettingsAction::RevealProjects);
            }
        });
        if projects_state == Some(false) {
            ui.label(
                RichText::new(format!("`{}` was not found", projects_path.display()))
                    .size(11.0)
                    .color(palette.error),
            );
        }
    });

    ui.add_space(10.0);

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            widgets::section_heading(
                ui,
                i18n::t("settings.health_title"),
                i18n::t("settings.health_subtitle"),
                palette,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(i18n::t("settings.health_recheck")).clicked() {
                    action = Some(SettingsAction::RecheckHealth);
                }
            });
        });
        ui.add_space(6.0);

        match view.health {
            Some(report) => {
                if report.all_ok() {
                    widgets::badge(ui, i18n::t("health.all_ok"), palette.success);
                    ui.add_space(4.0);
                }
                for check in &report.checks {
                    ui.horizontal_wrapped(|ui| {
                        let color = if check.ok {
                            palette.success
                        } else {
                            palette.error
                        };
                        ui.label(RichText::new("●").size(10.0).color(color));
                        ui.label(
                            RichText::new(i18n::t(check.label))
                                .size(12.0)
                                .strong()
                                .color(palette.text),
                        );
                        if !check.ok {
                            ui.label(
                                RichText::new(i18n::t("health.missing"))
                                    .size(11.0)
                                    .color(palette.error),
                            );
                        }
                        ui.label(
                            RichText::new(check.detail.as_str())
                                .size(11.0)
                                .color(palette.muted),
                        );
                        if !check.ok {
                            match check.fix {
                                HealthFix::InstallDotnet => {
                                    if ui.small_button(i18n::t("health.install")).clicked() {
                                        action = Some(SettingsAction::InstallDotnet);
                                    }
                                }
                                HealthFix::InstallWebview2 => {
                                    if ui.small_button(i18n::t("health.install")).clicked() {
                                        action = Some(SettingsAction::InstallWebview2);
                                    }
                                }
                                HealthFix::Settings | HealthFix::None => {}
                            }
                        }
                    });
                }
            }
            None => {
                ui.label(
                    RichText::new(i18n::t("health.checking"))
                        .size(11.5)
                        .color(palette.muted),
                );
            }
        }
    });

    ui.add_space(10.0);

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section_heading(
            ui,
            i18n::t("settings.appearance_title"),
            i18n::t("settings.appearance_subtitle"),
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
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(i18n::t("settings.language_label"))
                    .size(12.0)
                    .color(palette.muted),
            );
            egui::ComboBox::from_id_salt("language_select")
                .selected_text(view.language.label())
                .show_ui(ui, |ui| {
                    for option in Language::ALL {
                        if ui
                            .selectable_value(view.language, option, option.label())
                            .changed()
                        {
                            i18n::set_language(option);
                        }
                    }
                });
        });
        ui.label(
            RichText::new(i18n::t("settings.system_hint"))
                .size(11.5)
                .color(palette.muted),
        );
        ui.label(
            RichText::new(i18n::t("settings.language_hint"))
                .size(11.5)
                .color(palette.muted),
        );
    });

    ui.add_space(10.0);

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section_heading(
            ui,
            i18n::t("settings.steam_title"),
            i18n::t("settings.steam_subtitle"),
            palette,
        );

        ui.add_space(8.0);
        widgets::field_label(
            ui,
            i18n::t("settings.username_label"),
            i18n::t("settings.username_hint"),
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
            i18n::t("settings.password_label"),
            i18n::t("settings.password_hint"),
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
            let show_label = if *view.show_password {
                i18n::t("common.hide")
            } else {
                i18n::t("common.show")
            };
            if ui.button(show_label).clicked() {
                *view.show_password = !*view.show_password;
            }
            if !view.draft.username.trim().is_empty()
                && ui
                    .button(i18n::t("settings.forget"))
                    .on_hover_text("Remove the password stored in Windows Credential Manager")
                    .clicked()
            {
                action = Some(SettingsAction::ForgetPassword);
            }
        });

        if view.draft.username.trim().is_empty() && !view.draft.password.is_empty() {
            ui.label(
                RichText::new(i18n::t("settings.password_without_user"))
                    .size(11.5)
                    .color(palette.error),
            );
        }

        ui.label(
            RichText::new(i18n::t("settings.guard_hint"))
                .size(11.5)
                .color(palette.muted),
        );
    });

    ui.add_space(10.0);

    widgets::card_frame(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section_heading(
            ui,
            i18n::t("settings.apply_title"),
            i18n::t("settings.apply_subtitle"),
            palette,
        );
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            let can_save = !view.draft.depot_downloader_path.trim().is_empty()
                && !view.draft.myprojects_path.trim().is_empty();
            let mut save_label = i18n::t("settings.save").to_string();
            if changed {
                save_label.push_str(" *");
            }
            let save = ui
                .add_enabled(
                    can_save,
                    Button::new(RichText::new(save_label).strong().color(Color32::WHITE))
                        .fill(palette.accent)
                        .stroke(Stroke::NONE),
                )
                .on_hover_text("Ctrl+S");
            if save.clicked() {
                action = Some(SettingsAction::Save);
            }

            if ui.button(i18n::t("settings.test")).clicked() {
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
            i18n::t("settings.config_title"),
            i18n::t("settings.config_subtitle"),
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
        if ui.button(i18n::t("settings.open_config")).clicked() {
            action = Some(SettingsAction::OpenConfig);
        }
    });

    action
}
