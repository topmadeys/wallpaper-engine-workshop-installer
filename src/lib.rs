//! Shared backend for the Wallpaper Workshop Installer CLI and GUI.
//!
//! The CLI binary and the GUI binary both use these modules. Keeping the
//! download, install, configuration, and diagnostics code here means the GUI
//! never has to scrape console output or reimplement backend behavior.

#![forbid(unsafe_code)]

pub mod config;
pub mod credentials;
pub mod downloader;
pub mod installer;
pub mod local_steam;
pub mod workshop;

/// Wallpaper Engine's Steam application ID.
pub const APP_ID: u32 = 431960;
