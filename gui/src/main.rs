//! Desktop frontend for the Wallpaper Workshop Installer.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod app;
mod bridge;
mod errors;
mod model;
mod single_instance;
mod theme;
mod ui;
mod workshop_browser;

fn main() -> eframe::Result<()> {
    let listener = match single_instance::claim() {
        single_instance::Instance::Primary(listener) => listener,
        single_instance::Instance::Secondary => return Ok(()),
    };
    let focus = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 780.0])
            .with_min_inner_size([860.0, 640.0])
            .with_title("Wallpaper Workshop")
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
