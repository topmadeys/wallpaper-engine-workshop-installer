//! UI strings and language switching.
//!
//! The catalog is a plain table so a new language only touches this file.
//! Backend errors and downloader output stay in English: they are diagnostics,
//! not chrome.
//!
//! Keys are looked up at draw time, so changing the language repaints without
//! restarting the app.

use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    English,
    German,
}

impl Language {
    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "Deutsch",
        }
    }

    fn index(self) -> u8 {
        match self {
            Self::English => 0,
            Self::German => 1,
        }
    }

    fn from_index(index: u8) -> Self {
        match index {
            1 => Self::German,
            _ => Self::English,
        }
    }
}

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(language: Language) {
    LANGUAGE.store(language.index(), Ordering::Relaxed);
}

pub fn language() -> Language {
    Language::from_index(LANGUAGE.load(Ordering::Relaxed))
}

/// Returns the active translation, falling back to English for keys the extra
/// language has not covered yet.
pub fn t(key: &'static str) -> &'static str {
    match language() {
        Language::English => english(key).unwrap_or("?"),
        Language::German => german(key).or_else(|| english(key)).unwrap_or("?"),
    }
}

macro_rules! english_catalog {
    ($($key:literal => $value:literal),+ $(,)?) => {
        #[allow(dead_code)]
        pub const KEYS: &[&str] = &[$($key),+];

        fn english(key: &str) -> Option<&'static str> {
            match key {
                $($key => Some($value),)+
                _ => None,
            }
        }
    };
}

macro_rules! german_catalog {
    ($($key:literal => $value:literal),+ $(,)?) => {
        fn german(key: &str) -> Option<&'static str> {
            match key {
                $($key => Some($value),)+
                _ => None,
            }
        }
    };
}

english_catalog! {
    "tab.queue" => "Queue",
    "tab.history" => "History",
    "tab.browse" => "Browse",
    "tab.installed" => "Installed",
    "tab.settings" => "Settings",

    "common.cancel" => "Cancel",
    "common.retry" => "Retry",
    "common.open_folder" => "Open folder",
    "common.copy" => "Copy",
    "common.copy_all" => "Copy all",
    "common.clear" => "Clear",
    "common.save" => "Save",
    "common.reload" => "Reload",
    "common.revert" => "Revert",
    "common.test" => "Test",
    "common.select_exe" => "Select exe...",
    "common.select_folder" => "Select folder...",
    "common.show" => "Show",
    "common.hide" => "Hide",
    "common.dismiss" => "Dismiss",
    "common.refresh" => "Refresh",
    "common.search" => "Search",
    "common.sort" => "Sort",
    "common.name" => "Name",
    "common.size" => "Size",
    "common.newest" => "Newest",
    "common.all" => "All",
    "common.warnings" => "Warnings",
    "common.errors" => "Errors",
    "common.none" => "None",
    "common.open_settings" => "Open settings",
    "common.reveal" => "Reveal",

    "header.settings" => "Settings",
    "header.show_activity" => "Show activity",
    "header.hide_activity" => "Hide activity",
    "header.open_projects" => "Open myprojects",
    "header.theme_light" => "Light mode",
    "header.theme_dark" => "Dark mode",
    "header.active" => "{} active",

    "queue.title" => "Download queue",
    "queue.subtitle" => "Paste a Workshop link, drop one on the window, or pick one in Browse.",
    "queue.add_title" => "Add a wallpaper",
    "queue.add_hint" => "Paste a Steam Community link, a steam:// link, or a numeric Workshop ID.",
    "queue.detected_one" => "Item #{} detected",
    "queue.detected_many" => "{} items detected",
    "queue.item_count" => "{} items",
    "queue.add_many" => "Add {} items",
    "queue.clear_input" => "Clear input",
    "queue.placeholder" => "https://steamcommunity.com/sharedfiles/filedetails/?id=...",
    "queue.add" => "Add to queue",
    "queue.empty_title" => "Nothing in the queue",
    "queue.empty_body" => "Paste a Workshop link above, or drop one anywhere in the window.",
    "queue.clear_finished" => "Clear finished",
    "queue.retry_failed" => "Retry failed",
    "queue.pause" => "Pause queue",
    "queue.resume" => "Resume queue",
    "queue.paused" => "Paused",
    "queue.cancel" => "Cancel",
    "queue.remove" => "Remove",
    "queue.view_workshop" => "View on Workshop",
    "queue.copy_id" => "Copy ID",
    "queue.open_folder" => "Open folder",
    "queue.status.queued" => "Queued",
    "queue.status.preparing" => "Preparing",
    "queue.status.downloading" => "Downloading",
    "queue.status.inspecting" => "Inspecting",
    "queue.status.installing" => "Installing",
    "queue.status.done" => "Installed",
    "queue.status.failed" => "Failed",
    "queue.status.cancelling" => "Cancelling",
    "queue.status.cancelled" => "Cancelled",
    "queue.eta_left" => "{} left",
    "queue.estimating" => "estimating...",

    "history.title" => "Install history",
    "history.subtitle" => "Newest first. Search by title or Workshop ID.",
    "history.search_hint" => "Search title or ID",
    "history.filter.installed" => "Installed",
    "history.filter.failed" => "Failed",
    "history.clear" => "Clear history",
    "history.empty_title" => "No installs yet",
    "history.empty_body" => "Items appear here after an install finishes or fails.",
    "history.no_match_title" => "No matching history",
    "history.no_match_body" => "Try a shorter search or a different filter.",
    "history.count" => "{} shown",
    "history.showing_last" => "Showing the newest {} of {}",
    "history.today" => "Today",
    "history.yesterday" => "Yesterday",

    "browse.hero_title" => "Find a wallpaper",
    "browse.hero_body" => "The embedded browser opens the Wallpaper Engine Workshop. Every item page you visit is queued here automatically.",
    "browse.open" => "Open Workshop browser",
    "browse.close" => "Close browser",
    "browse.open_hint" => "The browser runs in its own window. Links you visit are captured without navigating away.",
    "browse.pending_title" => "Captured in this session",
    "browse.install_all" => "Install all",
    "browse.install_selected" => "Install selected",
    "browse.none_pending" => "No links captured yet. Open the browser and click a wallpaper.",
    "browse.recent" => "Recently installed",
    "browse.loading_meta" => "Loading details...",

    "installed.title" => "Installed wallpapers",
    "installed.subtitle" => "Everything found in your myprojects folder.",
    "installed.refresh" => "Refresh",
    "installed.open_root" => "Open myprojects",
    "installed.empty_title" => "No wallpapers installed yet",
    "installed.empty_body" => "Queue something in Browse and it will show up here.",
    "installed.open" => "Open",
    "installed.delete" => "Delete",
    "installed.workshop" => "Workshop",
    "installed.no_match" => "No wallpaper matches that search.",
    "installed.search_hint" => "Search installed wallpapers",
    "installed.sort" => "Sort",

    "settings.paths_title" => "Installation paths",
    "settings.paths_subtitle" => "These are the same values the command-line tool reads from config.toml.",
    "settings.depot_label" => "DepotDownloaderMod executable",
    "settings.depot_hint" => "Absolute path, or a path relative to the folder containing config.toml.",
    "settings.projects_label" => "Wallpaper Engine myprojects folder",
    "settings.projects_hint" => "Usually <SteamLibrary>/steamapps/common/wallpaper_engine/projects/myprojects.",
    "settings.appearance_title" => "Appearance",
    "settings.appearance_subtitle" => "Changes apply immediately and are remembered between launches.",
    "settings.system_hint" => "System follows the Windows app theme.",
    "settings.language_label" => "Language",
    "settings.language_hint" => "Only the interface changes; downloader output stays in English.",
    "settings.steam_title" => "Steam account",
    "settings.steam_subtitle" => "Optional. Wallpaper Engine is a paid app, so an account that owns it is normally required.",
    "settings.username_label" => "Username",
    "settings.username_hint" => "Leave empty for an anonymous session.",
    "settings.password_label" => "Password",
    "settings.password_hint" => "Saved in Windows Credential Manager. Leave empty to keep the stored password.",
    "settings.forget" => "Forget saved",
    "settings.password_without_user" => "A password without a username is rejected. Add a username or clear the password.",
    "settings.guard_hint" => "If Steam asks for a code, the GUI opens a Steam Guard dialog during the download. Set both a username and password; without a password it cannot answer the login prompt.",
    "settings.apply_title" => "Apply changes",
    "settings.apply_subtitle" => "Saving validates both paths before writing the shared config file.",
    "settings.save" => "Save settings",
    "settings.test" => "Test configuration",
    "settings.config_title" => "Shared configuration file",
    "settings.config_subtitle" => "The GUI and CLI use this exact file, so changes stay in sync.",
    "settings.open_config" => "Open config.toml",

    "dialog.update_title" => "Update available",
    "dialog.update_body" => "Wallpaper Workshop {} is ready to download.",
    "dialog.update_notes" => "What changed",
    "dialog.update_size" => "Download size: {}",
    "dialog.update_now" => "Update",
    "dialog.later" => "Cancel",
    "dialog.update_busy" => "Finish the active download first; the updater closes the Workshop browser while it replaces files.",
    "dialog.guard_title" => "Steam Guard code",
    "dialog.guard_body" => "Steam sent a code to your email or authenticator. Enter it to continue the download.",
    "dialog.guard_code" => "Code",
    "dialog.guard_continue" => "Continue",
    "dialog.shortcut_title" => "Create shortcuts?",
    "dialog.shortcut_body" => "Put a Wallpaper Workshop shortcut where you can find it.",
    "dialog.shortcut_desktop" => "Desktop",
    "dialog.shortcut_start" => "Start menu",
    "dialog.shortcut_create" => "Create shortcuts",
    "dialog.shortcut_skip" => "Not now",
    "dialog.delete_title" => "Delete wallpaper?",
    "dialog.delete_body" => "This moves the folder to the Recycle Bin, so it can be restored.",
    "dialog.delete_confirm" => "Move to Recycle Bin",
    "dialog.close_title" => "Downloads are still running",
    "dialog.close_body" => "Closing now stops the jobs below.",
    "dialog.close_keep" => "Keep downloading",
    "dialog.close_stop" => "Stop and close",
    "dialog.close_installing" => "An install is finishing. The app closes as soon as it is safe.",

    "logs.title" => "Activity",
    "logs.show" => "Show activity",
    "logs.hide" => "Hide",
    "logs.clear" => "Clear",
    "logs.copy_all" => "Copy all",
    "logs.save" => "Save log...",
    "logs.auto_scroll" => "Auto-scroll",
    "logs.empty" => "Downloader output will appear here.",
    "logs.filter" => "Filter",
    "logs.showing_last" => "Showing the last {} of {} log lines.",

    "health.all_ok" => "All checks passed",
    "health.depot" => "DepotDownloader",
    "health.dotnet" => ".NET 9",
    "health.webview" => "WebView2",
    "health.projects" => "myprojects",
    "health.fix" => "Fix in Settings",

    "toast.installed_title" => "Installed",
    "toast.installed_body" => "{} is ready in Wallpaper Engine.",
    "toast.failed_title" => "Install failed",
    "toast.deleted_title" => "Moved to Recycle Bin",
    "toast.copied" => "Copied to clipboard",
    "toast.update_ready" => "Update downloaded. The app restarts to finish.",
}

german_catalog! {
    "tab.queue" => "Warteschlange",
    "tab.history" => "Verlauf",
    "tab.browse" => "Entdecken",
    "tab.installed" => "Installiert",
    "tab.settings" => "Einstellungen",

    "common.cancel" => "Abbrechen",
    "common.retry" => "Erneut versuchen",
    "common.open_folder" => "Ordner öffnen",
    "common.copy" => "Kopieren",
    "common.copy_all" => "Alles kopieren",
    "common.clear" => "Leeren",
    "common.save" => "Speichern",
    "common.reload" => "Neu laden",
    "common.revert" => "Zurücksetzen",
    "common.test" => "Testen",
    "common.select_exe" => "EXE wählen...",
    "common.select_folder" => "Ordner wählen...",
    "common.show" => "Anzeigen",
    "common.hide" => "Ausblenden",
    "common.dismiss" => "Schließen",
    "common.refresh" => "Aktualisieren",
    "common.search" => "Suchen",
    "common.sort" => "Sortieren",
    "common.name" => "Name",
    "common.size" => "Größe",
    "common.newest" => "Neueste",
    "common.all" => "Alle",
    "common.warnings" => "Warnungen",
    "common.errors" => "Fehler",
    "common.none" => "Keine",
    "common.open_settings" => "Einstellungen öffnen",
    "common.reveal" => "Anzeigen",

    "header.settings" => "Einstellungen",
    "header.show_activity" => "Aktivität anzeigen",
    "header.hide_activity" => "Aktivität ausblenden",
    "header.open_projects" => "myprojects öffnen",
    "header.theme_light" => "Heller Modus",
    "header.theme_dark" => "Dunkler Modus",
    "header.active" => "{} aktiv",

    "queue.title" => "Download-Warteschlange",
    "queue.subtitle" => "Workshop-Link einfügen, ins Fenster ziehen oder in Entdecken auswählen.",
    "queue.add_title" => "Wallpaper hinzufügen",
    "queue.add_hint" => "Steam-Community-Link, steam://-Link oder numerische Workshop-ID einfügen.",
    "queue.detected_one" => "Artikel #{} erkannt",
    "queue.detected_many" => "{} Artikel erkannt",
    "queue.item_count" => "{} Einträge",
    "queue.add_many" => "{} hinzufügen",
    "queue.clear_input" => "Eingabe leeren",
    "queue.placeholder" => "https://steamcommunity.com/sharedfiles/filedetails/?id=...",
    "queue.add" => "Hinzufügen",
    "queue.empty_title" => "Warteschlange ist leer",
    "queue.empty_body" => "Workshop-Link oben einfügen oder irgendwo ins Fenster ziehen.",
    "queue.clear_finished" => "Fertige entfernen",
    "queue.retry_failed" => "Fehlgeschlagene wiederholen",
    "queue.pause" => "Warteschlange pausieren",
    "queue.resume" => "Warteschlange fortsetzen",
    "queue.paused" => "Pausiert",
    "queue.cancel" => "Abbrechen",
    "queue.remove" => "Entfernen",
    "queue.view_workshop" => "Im Workshop ansehen",
    "queue.copy_id" => "ID kopieren",
    "queue.open_folder" => "Ordner öffnen",
    "queue.status.queued" => "Wartet",
    "queue.status.preparing" => "Vorbereiten",
    "queue.status.downloading" => "Wird geladen",
    "queue.status.inspecting" => "Wird geprüft",
    "queue.status.installing" => "Wird installiert",
    "queue.status.done" => "Installiert",
    "queue.status.failed" => "Fehlgeschlagen",
    "queue.status.cancelling" => "Wird abgebrochen",
    "queue.status.cancelled" => "Abgebrochen",
    "queue.eta_left" => "noch {}",
    "queue.estimating" => "wird geschätzt...",

    "history.title" => "Installationsverlauf",
    "history.subtitle" => "Neueste zuerst. Nach Titel oder Workshop-ID suchen.",
    "history.search_hint" => "Titel oder ID suchen",
    "history.filter.installed" => "Installiert",
    "history.filter.failed" => "Fehlgeschlagen",
    "history.clear" => "Verlauf leeren",
    "history.empty_title" => "Noch keine Installationen",
    "history.empty_body" => "Einträge erscheinen nach Abschluss oder Fehler einer Installation.",
    "history.no_match_title" => "Kein Treffer",
    "history.no_match_body" => "Kürzere Suche oder anderen Filter versuchen.",
    "history.count" => "{} angezeigt",
    "history.showing_last" => "Die neuesten {} von {} werden angezeigt",
    "history.today" => "Heute",
    "history.yesterday" => "Gestern",

    "browse.hero_title" => "Wallpaper finden",
    "browse.hero_body" => "Der eingebettete Browser öffnet den Wallpaper Engine Workshop. Jede besuchte Artikelseite landet automatisch hier.",
    "browse.open" => "Workshop-Browser öffnen",
    "browse.close" => "Browser schließen",
    "browse.open_hint" => "Der Browser läuft in einem eigenen Fenster. Besuchte Links werden übernommen, ohne die Seite zu verlassen.",
    "browse.pending_title" => "In dieser Sitzung erfasst",
    "browse.install_all" => "Alle installieren",
    "browse.install_selected" => "Auswahl installieren",
    "browse.none_pending" => "Noch keine Links erfasst. Browser öffnen und ein Wallpaper anklicken.",
    "browse.recent" => "Zuletzt installiert",
    "browse.loading_meta" => "Details werden geladen...",

    "installed.title" => "Installierte Wallpaper",
    "installed.subtitle" => "Alles aus deinem myprojects-Ordner.",
    "installed.refresh" => "Aktualisieren",
    "installed.open_root" => "myprojects öffnen",
    "installed.empty_title" => "Noch keine Wallpaper installiert",
    "installed.empty_body" => "In Entdecken etwas einreihen, dann erscheint es hier.",
    "installed.open" => "Öffnen",
    "installed.delete" => "Löschen",
    "installed.workshop" => "Workshop",
    "installed.no_match" => "Kein Wallpaper passt zur Suche.",
    "installed.search_hint" => "Installierte Wallpaper suchen",
    "installed.sort" => "Sortieren",

    "settings.paths_title" => "Installationspfade",
    "settings.paths_subtitle" => "Dieselben Werte, die das Kommandozeilenwerkzeug aus config.toml liest.",
    "settings.depot_label" => "DepotDownloaderMod-EXE",
    "settings.depot_hint" => "Absoluter Pfad oder relativ zum Ordner mit config.toml.",
    "settings.projects_label" => "Wallpaper Engine myprojects-Ordner",
    "settings.projects_hint" => "Meist <SteamLibrary>/steamapps/common/wallpaper_engine/projects/myprojects.",
    "settings.appearance_title" => "Darstellung",
    "settings.appearance_subtitle" => "Änderungen gelten sofort und bleiben zwischen Starts erhalten.",
    "settings.system_hint" => "System folgt dem Windows-App-Design.",
    "settings.language_label" => "Sprache",
    "settings.language_hint" => "Nur die Oberfläche ändert sich; Downloader-Ausgaben bleiben englisch.",
    "settings.steam_title" => "Steam-Konto",
    "settings.steam_subtitle" => "Optional. Wallpaper Engine ist kostenpflichtig, daher ist normalerweise ein Konto mit Besitz nötig.",
    "settings.username_label" => "Benutzername",
    "settings.username_hint" => "Leer lassen für eine anonyme Sitzung.",
    "settings.password_label" => "Passwort",
    "settings.password_hint" => "Gespeichert im Windows-Anmeldeinformationsmanager. Leer lassen, um das Passwort zu behalten.",
    "settings.forget" => "Gespeichertes löschen",
    "settings.password_without_user" => "Ein Passwort ohne Benutzername wird abgelehnt. Benutzername ergänzen oder Passwort löschen.",
    "settings.guard_hint" => "Fragt Steam nach einem Code, öffnet die GUI während des Downloads einen Steam-Guard-Dialog. Benutzername und Passwort setzen; ohne Passwort kann die Anmeldung nicht beantwortet werden.",
    "settings.apply_title" => "Änderungen anwenden",
    "settings.apply_subtitle" => "Beim Speichern werden beide Pfade geprüft, bevor die gemeinsame Datei geschrieben wird.",
    "settings.save" => "Einstellungen speichern",
    "settings.test" => "Konfiguration testen",
    "settings.config_title" => "Gemeinsame Konfigurationsdatei",
    "settings.config_subtitle" => "GUI und CLI nutzen genau diese Datei, Änderungen bleiben synchron.",
    "settings.open_config" => "config.toml öffnen",

    "dialog.update_title" => "Update verfügbar",
    "dialog.update_body" => "Wallpaper Workshop {} kann heruntergeladen werden.",
    "dialog.update_notes" => "Änderungen",
    "dialog.update_size" => "Downloadgröße: {}",
    "dialog.update_now" => "Aktualisieren",
    "dialog.later" => "Abbrechen",
    "dialog.update_busy" => "Erst den aktiven Download beenden; das Update schließt den Workshop-Browser, während es Dateien ersetzt.",
    "dialog.guard_title" => "Steam-Guard-Code",
    "dialog.guard_body" => "Steam hat einen Code an E-Mail oder Authenticator gesendet. Code eingeben, um den Download fortzusetzen.",
    "dialog.guard_code" => "Code",
    "dialog.guard_continue" => "Weiter",
    "dialog.shortcut_title" => "Verknüpfungen anlegen?",
    "dialog.shortcut_body" => "Wallpaper Workshop als Verknüpfung ablegen, wo du sie findest.",
    "dialog.shortcut_desktop" => "Desktop",
    "dialog.shortcut_start" => "Startmenü",
    "dialog.shortcut_create" => "Verknüpfungen anlegen",
    "dialog.shortcut_skip" => "Nicht jetzt",
    "dialog.delete_title" => "Wallpaper löschen?",
    "dialog.delete_body" => "Der Ordner wandert in den Papierkorb und kann wiederhergestellt werden.",
    "dialog.delete_confirm" => "In den Papierkorb",
    "dialog.close_title" => "Downloads laufen noch",
    "dialog.close_body" => "Beim Schließen werden die folgenden Aufträge gestoppt.",
    "dialog.close_keep" => "Weiter herunterladen",
    "dialog.close_stop" => "Stoppen und schließen",
    "dialog.close_installing" => "Eine Installation wird abgeschlossen. Die App schließt, sobald es sicher ist.",

    "logs.title" => "Aktivität",
    "logs.show" => "Aktivität anzeigen",
    "logs.hide" => "Ausblenden",
    "logs.clear" => "Leeren",
    "logs.copy_all" => "Alles kopieren",
    "logs.save" => "Protokoll speichern...",
    "logs.auto_scroll" => "Auto-Scroll",
    "logs.empty" => "Downloader-Ausgaben erscheinen hier.",
    "logs.filter" => "Filter",
    "logs.showing_last" => "Die letzten {} von {} Zeilen werden angezeigt.",

    "health.all_ok" => "Alle Prüfungen bestanden",
    "health.depot" => "DepotDownloader",
    "health.dotnet" => ".NET 9",
    "health.webview" => "WebView2",
    "health.projects" => "myprojects",
    "health.fix" => "In Einstellungen beheben",

    "toast.installed_title" => "Installiert",
    "toast.installed_body" => "{} ist in Wallpaper Engine bereit.",
    "toast.failed_title" => "Installation fehlgeschlagen",
    "toast.deleted_title" => "In den Papierkorb verschoben",
    "toast.copied" => "In die Zwischenablage kopiert",
    "toast.update_ready" => "Update geladen. Die App startet zum Abschluss neu.",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_both_languages() {
        for key in KEYS {
            assert_ne!(english(key), None, "missing English for {key}");
            assert_ne!(german(key), None, "missing German for {key}");
        }
    }

    #[test]
    fn unknown_keys_do_not_panic() {
        set_language(Language::German);
        assert_eq!(t("no.such.key"), "?");
    }
}
