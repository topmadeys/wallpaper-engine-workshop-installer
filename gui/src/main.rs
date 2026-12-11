//! Desktop frontend for the Wallpaper Workshop Installer.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(unsafe_code)]

mod app;
mod bridge;
mod browser;
mod errors;
mod health;
mod i18n;
mod installed;
mod model;
mod shortcut;
mod single_instance;
mod taskbar;
mod theme;
mod ui;
mod updater;
mod workshop_browser;
mod workshop_meta;

fn main() -> eframe::Result<()> {
    // The Workshop browser is this same executable, launched as a child
    // process because winit allows one event loop per process.
    if std::env::args().nth(1).as_deref() == Some("--workshop-browser") {
        browser::run();
        return Ok(());
    }

    let listener = match single_instance::claim() {
        single_instance::Instance::Primary(listener) => listener,
        single_instance::Instance::Secondary => return Ok(()),
    };
    let focus = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));

    let icon = image::load_from_memory(include_bytes!("../../assets/logo.png"))
        .ok()
        .map(|image| {
            let rgba = image.to_rgba8();
            let (width, height) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }
        });

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 780.0])
            .with_min_inner_size([860.0, 640.0])
            .with_title("Wallpaper Workshop")
            .with_icon(icon.unwrap_or_default())
            .with_clamp_size_to_monitor_size(true)
            .with_window_level(egui::WindowLevel::Normal),
        persist_window: true,
        ..Default::default()
    };

    eframe::run_native(
        "wallpaper-workshop-gui",
        native_options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, listener, focus)))),
    )
}
