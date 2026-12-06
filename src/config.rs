//! Configuration loading, validation, and first-run template generation.
//!
//! The CLI and the GUI share the exact same `config.toml` format. The GUI uses
//! [`read_file`], [`save_file`], and [`ensure_template`] so editing settings in
//! the GUI writes the same file the CLI reads.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use colored::Colorize;
use serde::{Deserialize, Serialize};

/// Fresh installs leave the library path empty on purpose: guessing another
/// machine's Steam library makes a broken configuration look valid.
const DEFAULT_MYPROJECTS: &str = "";

const DEFAULT_DEPOT_DOWNLOADER: &str = "DepotDownloaderMod/DepotDownloaderMod.exe";

const TEMPLATE_COMMENT: &str = "# Wallpaper Workshop Installer configuration
#
# Paths may be absolute (recommended) or relative to this config.toml file.
# Use forward slashes or escaped backslashes in TOML strings.
";

/// Raw, editable representation of `config.toml`.
///
/// Paths are kept exactly as the user wrote them. Use [`ConfigFile::resolve`]
/// to turn them into absolute paths relative to the config file's directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFile {
    #[serde(default)]
    pub depot_downloader_path: String,
    #[serde(default)]
    pub myprojects_path: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

/// Fully resolved configuration used by the application.
#[derive(Debug, Clone)]
pub struct AppConfig {
    /// Absolute path to DepotDownloaderMod.exe.
    pub depot_downloader_path: PathBuf,
    /// Absolute path to Wallpaper Engine's `projects/myprojects` directory.
    pub myprojects_path: PathBuf,
    /// Optional Steam account. Empty strings are treated as absent.
    pub username: Option<String>,
    /// Optional Steam password. Empty strings are treated as absent.
    pub password: Option<String>,
    /// Absolute path of the config file that produced this configuration.
    pub source_path: PathBuf,
}

impl ConfigFile {
    /// Builds a starter configuration for `config_path`, pointing at a nearby
    /// DepotDownloaderMod when possible.
    pub fn suggested(config_path: &Path) -> Self {
        let config_directory = config_path.parent().unwrap_or_else(|| Path::new("."));
        let depot_downloader = if config_directory
            .join("DepotDownloaderMod")
            .join("DepotDownloaderMod.exe")
            .is_file()
        {
            "DepotDownloaderMod/DepotDownloaderMod.exe"
        } else if config_directory.join("DepotDownloader.exe").is_file() {
            "DepotDownloader.exe"
        } else {
            DEFAULT_DEPOT_DOWNLOADER
        };

        Self {
            depot_downloader_path: depot_downloader.to_string(),
            myprojects_path: DEFAULT_MYPROJECTS.to_string(),
            username: None,
            password: None,
        }
    }

    /// Resolves relative paths and normalizes blank credentials. This checks
    /// that the required fields are present but does not touch the filesystem;
    /// call [`AppConfig::validate`] for existence checks.
    pub fn resolve(&self, config_path: &Path) -> Result<AppConfig> {
        let depot_downloader_path = self.depot_downloader_path.trim();
        let myprojects_path = self.myprojects_path.trim();

        if depot_downloader_path.is_empty() {
            bail!(
                "`depot_downloader_path` is empty in `{}`; set it to the path of DepotDownloaderMod.exe",
                config_path.display()
            );
        }
        if myprojects_path.is_empty() {
            bail!(
                "`myprojects_path` is empty in `{}`; set it to Wallpaper Engine's projects/myprojects folder",
                config_path.display()
            );
        }

        let config_directory = config_path.parent().unwrap_or_else(|| Path::new("."));
        let username = normalize_username(self.username.clone());
        // A password in the file wins; otherwise use Windows Credential Manager.
        let password = normalize_password(self.password.clone()).or_else(|| {
            username
                .as_deref()
                .and_then(crate::credentials::stored_password)
        });

        Ok(AppConfig {
            depot_downloader_path: resolve_path(config_directory, depot_downloader_path),
            myprojects_path: resolve_path(config_directory, myprojects_path),
            username,
            password,
            source_path: config_path.to_path_buf(),
        })
    }

    /// Renders the commented first-run template. The result is valid TOML.
    fn to_toml_template(&self) -> String {
        let mut template = String::from(TEMPLATE_COMMENT);
        template.push_str("\n# Path to DepotDownloaderMod.exe.\n");
        template.push_str(&format!(
            "depot_downloader_path = {}\n",
            toml_string(&self.depot_downloader_path)
        ));
        template.push_str(
            "\n# Wallpaper Engine's user project directory. Each wallpaper is installed as a\n\
             # sub-folder containing project.json. Set this to your own path, for example:\n\
             # myprojects_path = \"<SteamLibrary>/steamapps/common/wallpaper_engine/projects/myprojects\"\n",
        );
        template.push_str(&format!(
            "myprojects_path = {}\n",
            toml_string(&self.myprojects_path)
        ));
        template.push_str(
            "\n# Optional Steam credentials.\n\
             #\n\
             # Wallpaper Engine is a paid app, so anonymous sessions are normally not allowed\n\
             # to download its workshop depots. If downloads fail with AccessDenied, set a\n\
             # Steam account that owns Wallpaper Engine.\n\
             #\n\
             # SECURITY: The GUI stores the password in Windows Credential Manager and only\n\
             # writes it here if that fails. A password left in this file is plain text.\n\
             # Leave it empty when using the GUI; the CLI prompts when no stored password\n\
             # exists.\n\
             #\n",
        );

        match (&self.username, &self.password) {
            (Some(username), Some(password)) => {
                template.push_str(&format!("username = {}\n", toml_string(username)));
                template.push_str(&format!("password = {}\n", toml_string(password)));
            }
            (Some(username), None) => {
                template.push_str(&format!("username = {}\n", toml_string(username)));
                template.push_str("# password = \"your_steam_password\"\n");
            }
            _ => {
                template.push_str("# username = \"your_steam_username\"\n");
                template.push_str("# password = \"your_steam_password\"\n");
            }
        }

        template
    }
}

/// Resolves the default location for `config.toml`.
///
/// An existing file in the current working directory takes precedence, which
/// keeps `cargo run` convenient during development. Otherwise the file lives
/// next to the executable, with a short ancestor search so a GUI built into
/// `target/release` finds the workspace root's configuration during
/// development. The ancestor search is only a fallback; it never overrides an
/// existing file next to the executable.
pub fn default_config_path() -> PathBuf {
    let current_dir_config = std::env::current_dir()
        .ok()
        .map(|directory| directory.join("config.toml"));

    if let Some(path) = &current_dir_config {
        if path.is_file() {
            return path.clone();
        }
    }

    if let Ok(executable) = std::env::current_exe() {
        if let Some(directory) = executable.parent() {
            let next_to_executable = directory.join("config.toml");
            if next_to_executable.is_file() {
                return next_to_executable;
            }

            for ancestor in directory.ancestors().skip(1).take(3) {
                let candidate = ancestor.join("config.toml");
                if candidate.is_file() {
                    return candidate;
                }
            }

            return next_to_executable;
        }
    }

    current_dir_config.unwrap_or_else(|| PathBuf::from("config.toml"))
}

/// Loads and validates the configuration, creating a commented template on
/// first run. When a template is created, the user is given a chance to edit it
/// and retry without restarting the program.
pub fn load_or_initialize(config_path: &Path) -> Result<AppConfig> {
    match ensure_template(config_path) {
        Ok(false) => load_and_validate(config_path),
        Ok(true) => {
            print_template_instructions(config_path);
            prompt_until_valid(config_path)
        }
        Err(error) => Err(error),
    }
}

/// Creates a starter `config.toml` if it does not exist.
///
/// Returns `true` when a new template was written and `false` when the file
/// already existed. Existing files are never overwritten.
pub fn ensure_template(config_path: &Path) -> Result<bool> {
    match fs::metadata(config_path) {
        Ok(metadata) if metadata.is_file() => Ok(false),
        Ok(_) => bail!(
            "config path `{}` exists but is not a file",
            config_path.display()
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            write_template(config_path)?;
            Ok(true)
        }
        Err(error) => Err(error)
            .with_context(|| format!("could not inspect config file `{}`", config_path.display())),
    }
}

/// Reads and parses `config.toml` without touching the filesystem paths inside
/// it. This is what the GUI settings panel edits.
pub fn read_file(config_path: &Path) -> Result<ConfigFile> {
    let contents = fs::read_to_string(config_path)
        .with_context(|| format!("could not read config file `{}`", config_path.display()))?;

    toml::from_str(&contents).with_context(|| {
        format!(
            "could not parse `{}` as TOML; check the field names and string quoting \
             (or delete the file to generate a fresh template)",
            config_path.display()
        )
    })
}

/// Loads, parses, resolves, and validates an existing config file.
pub fn load_and_validate(config_path: &Path) -> Result<AppConfig> {
    let config_file = read_file(config_path)?;
    let config = config_file.resolve(config_path)?;
    config.validate()?;
    Ok(config)
}

/// Writes `file` to `config_path` while preserving existing comments and
/// unrecognized formatting as much as `toml_edit` allows.
///
/// The write is intentionally explicit: the GUI calls this only after it has
/// validated the resolved configuration, so a bad edit cannot silently replace
/// a working configuration.
pub fn save_file(config_path: &Path, file: &ConfigFile) -> Result<()> {
    if let Some(parent) = config_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!(
                    "could not create the config directory `{}`",
                    parent.display()
                )
            })?;
        }
    }

    let existing = match fs::read_to_string(config_path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("could not read config file `{}`", config_path.display()))
        }
    };

    let mut document = if existing.trim().is_empty() {
        format!("{TEMPLATE_COMMENT}\n")
            .parse::<toml_edit::DocumentMut>()
            .with_context(|| "could not prepare a new config document")?
    } else {
        existing
            .parse::<toml_edit::DocumentMut>()
            .with_context(|| {
                format!(
                "could not parse `{}` as TOML; fix or delete the file before saving from the GUI",
                config_path.display()
            )
            })?
    };

    document["depot_downloader_path"] =
        toml_edit::value(file.depot_downloader_path.trim().to_string());
    document["myprojects_path"] = toml_edit::value(file.myprojects_path.trim().to_string());

    set_optional_string(
        &mut document,
        "username",
        file.username
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty()),
    );
    set_optional_string(
        &mut document,
        "password",
        file.password.as_deref().filter(|v| !v.is_empty()),
    );

    // Write a sibling file and rename it over the config, so a crash or power
    // loss cannot leave a truncated config.toml behind.
    let contents = document.to_string();
    let file_name = config_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "config.toml".to_string());
    let temporary = config_path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));

    fs::write(&temporary, contents)
        .with_context(|| format!("could not write config file `{}`", config_path.display()))?;
    if let Err(error) = fs::rename(&temporary, config_path) {
        let _ = fs::remove_file(&temporary);
        return Err(error)
            .with_context(|| format!("could not replace config file `{}`", config_path.display()));
    }
    Ok(())
}

fn set_optional_string(document: &mut toml_edit::DocumentMut, key: &str, value: Option<&str>) {
    match value {
        Some(value) => {
            document[key] = toml_edit::value(value);
        }
        None => {
            document.remove(key);
        }
    }
}

impl AppConfig {
    /// Checks every path and credential combination before any download is
    /// attempted. Error messages point directly at the setting to fix.
    pub fn validate(&self) -> Result<()> {
        if !self.depot_downloader_path.exists() {
            bail!(
                "DepotDownloaderMod.exe not found at `{}`.\n\
                 Check `depot_downloader_path` in `{}`.",
                self.depot_downloader_path.display(),
                self.source_path.display()
            );
        }
        if !self.depot_downloader_path.is_file() {
            bail!(
                "`{}` exists but is not a file.\n\
                 Set `depot_downloader_path` in `{}` to DepotDownloaderMod.exe.",
                self.depot_downloader_path.display(),
                self.source_path.display()
            );
        }

        if !self.myprojects_path.exists() {
            bail!(
                "Wallpaper Engine's myprojects folder not found at `{}`.\n\
                 Check `myprojects_path` in `{}`. It usually looks like:\n\
                 <SteamLibrary>/steamapps/common/wallpaper_engine/projects/myprojects",
                self.myprojects_path.display(),
                self.source_path.display()
            );
        }
        if !self.myprojects_path.is_dir() {
            bail!(
                "`{}` exists but is not a directory.\n\
                 `myprojects_path` in `{}` must point to the projects/myprojects folder.",
                self.myprojects_path.display(),
                self.source_path.display()
            );
        }

        if self.password.is_some() && self.username.is_none() {
            bail!(
                "A `password` is configured without a `username` in `{}`.\n\
                 Set `username` as well, or remove both fields to use an anonymous session.",
                self.source_path.display()
            );
        }

        Ok(())
    }

    /// Checks that the configured myprojects folder accepts new files. Used by
    /// the GUI settings checks; otherwise a read-only library only fails after
    /// the whole wallpaper has been downloaded.
    pub fn validate_myprojects_writable(&self) -> Result<()> {
        let probe = self.myprojects_path.join(format!(
            ".wallpaper-installer-write-test-{}",
            std::process::id()
        ));

        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
        {
            Ok(file) => {
                drop(file);
                let _ = fs::remove_file(&probe);
                Ok(())
            }
            Err(error) => Err(error).with_context(|| {
                format!(
                    "myprojects_path `{}` is not writable",
                    self.myprojects_path.display()
                )
            }),
        }
    }
}

/// Writes a heavily commented starter configuration. `create_new` is used so
/// an existing file is never silently overwritten.
fn write_template(config_path: &Path) -> Result<()> {
    if let Some(parent) = config_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!(
                    "could not create the config directory `{}`",
                    parent.display()
                )
            })?;
        }
    }

    let template = ConfigFile::suggested(config_path).to_toml_template();

    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(config_path)
        .with_context(|| {
            format!(
                "could not create config template `{}`",
                config_path.display()
            )
        })?;

    file.write_all(template.as_bytes()).with_context(|| {
        format!(
            "could not write config template `{}`",
            config_path.display()
        )
    })?;
    file.flush().with_context(|| {
        format!(
            "could not flush config template `{}`",
            config_path.display()
        )
    })?;

    Ok(())
}

/// Prints first-run instructions after [`ensure_template`] created the file.
fn print_template_instructions(config_path: &Path) {
    println!();
    println!(
        "{}",
        "No config.toml was found. A template has been created:"
            .yellow()
            .bold()
    );
    println!("  {}", config_path.display().to_string().cyan());
    println!();
    println!("Edit the two paths in that file and save it. Relative paths are");
    println!("resolved from the folder that contains config.toml.");
    println!();
    println!("Tip: notepad \"{}\"", config_path.display());
}

/// After creating a template, let the user edit it and retry until it loads.
/// This avoids forcing a restart while still failing cleanly in unattended
/// environments where stdin closes immediately.
fn prompt_until_valid(config_path: &Path) -> Result<AppConfig> {
    loop {
        print!(
            "{} ",
            "Press Enter to validate the config (or type 'exit' to quit):"
                .cyan()
                .bold()
        );
        io::stdout()
            .flush()
            .context("failed to flush the prompt to the console")?;

        let mut input = String::new();
        let read = io::stdin()
            .read_line(&mut input)
            .context("failed to read from the console")?;
        if read == 0 {
            bail!(
                "config template `{}` was created but stdin closed before it could be validated.\n\
                 Fill it in and run the program again.",
                config_path.display()
            );
        }

        let input = input.trim();
        if input.eq_ignore_ascii_case("exit") || input.eq_ignore_ascii_case("quit") {
            bail!(
                "config template `{}` was created. Fill it in and run the program again.",
                config_path.display()
            );
        }

        match load_and_validate(config_path) {
            Ok(config) => {
                println!("{}", "Configuration loaded successfully.".green());
                return Ok(config);
            }
            Err(error) => {
                println!();
                println!("{} {}", "Config is not ready:".red().bold(), error);
                println!(
                    "Fix `{}` and press Enter to try again.",
                    config_path.display()
                );
                println!();
            }
        }
    }
}

/// Resolves a configured path relative to the config file's directory.
pub fn resolve_path(config_directory: &Path, configured: &str) -> PathBuf {
    let path = PathBuf::from(configured);
    if path.is_absolute() {
        path
    } else {
        config_directory.join(path)
    }
}

fn normalize_username(value: Option<String>) -> Option<String> {
    value.and_then(|username| {
        let trimmed = username.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn normalize_password(value: Option<String>) -> Option<String> {
    value.filter(|password| !password.is_empty())
}

/// Produces a quoted TOML string using the same escaping rules as the parser.
fn toml_string(value: &str) -> String {
    toml_edit::Value::from(value).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_directory(label: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after the epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "wallpaper_config_test_{label}_{}_{}",
            std::process::id(),
            unique
        ))
    }

    #[test]
    fn resolves_relative_paths_from_config_directory() {
        let base = Path::new("D:/Games/Wallpaper");
        assert_eq!(
            resolve_path(base, "DepotDownloaderMod/DepotDownloaderMod.exe"),
            PathBuf::from("D:/Games/Wallpaper/DepotDownloaderMod/DepotDownloaderMod.exe")
        );
    }

    #[test]
    fn keeps_absolute_paths() {
        let base = Path::new("C:/ignored");
        assert_eq!(
            resolve_path(
                base,
                "D:/Games/SteamLibrary/steamapps/common/wallpaper_engine"
            ),
            PathBuf::from("D:/Games/SteamLibrary/steamapps/common/wallpaper_engine")
        );
    }

    #[test]
    fn normalizes_blank_credentials() {
        assert_eq!(normalize_username(Some("  ".to_string())), None);
        assert_eq!(
            normalize_username(Some(" user ".to_string())).as_deref(),
            Some("user")
        );
        assert_eq!(normalize_password(Some(String::new())), None);
        assert_eq!(
            normalize_password(Some(" secret ".to_string())).as_deref(),
            Some(" secret ")
        );
    }

    #[test]
    fn save_preserves_comments_and_updates_fields() {
        let directory = unique_temp_directory("save");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("config.toml");
        fs::write(
            &path,
            "# keep this comment\n\
             depot_downloader_path = \"old.exe\"\n\
             myprojects_path = \"old-projects\"\n\
             username = \"old-user\"\n",
        )
        .unwrap();

        let mut file = read_file(&path).unwrap();
        file.depot_downloader_path = "D:/Tools/DepotDownloaderMod.exe".to_string();
        file.myprojects_path = "D:/Steam/myprojects".to_string();
        file.username = Some("new-user".to_string());
        file.password = Some("secret-value".to_string());
        save_file(&path, &file).unwrap();

        let contents = fs::read_to_string(&path).unwrap();
        assert!(contents.contains("# keep this comment"));
        let reloaded = read_file(&path).unwrap();
        assert_eq!(reloaded.depot_downloader_path, file.depot_downloader_path);
        assert_eq!(reloaded.myprojects_path, file.myprojects_path);
        assert_eq!(reloaded.username.as_deref(), Some("new-user"));
        assert_eq!(reloaded.password.as_deref(), Some("secret-value"));

        file.username = None;
        file.password = None;
        save_file(&path, &file).unwrap();
        let reloaded = read_file(&path).unwrap();
        assert_eq!(reloaded.username, None);
        assert_eq!(reloaded.password, None);

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn template_creation_never_overwrites() {
        let directory = unique_temp_directory("template");
        let path = directory.join("config.toml");

        assert!(ensure_template(&path).unwrap());
        let original = fs::read_to_string(&path).unwrap();
        assert!(original.contains("depot_downloader_path"));
        assert!(original.contains("myprojects_path"));

        fs::write(
            &path,
            "depot_downloader_path = \"custom\"\nmyprojects_path = \"custom\"\n",
        )
        .unwrap();
        assert!(!ensure_template(&path).unwrap());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "depot_downloader_path = \"custom\"\nmyprojects_path = \"custom\"\n"
        );

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn suggested_config_contains_both_required_fields() {
        let suggested = ConfigFile::suggested(Path::new("D:/Wallpaper/config.toml"));
        assert!(!suggested.depot_downloader_path.is_empty());
        assert_eq!(suggested.myprojects_path, DEFAULT_MYPROJECTS);
        assert_eq!(suggested.username, None);
        assert_eq!(suggested.password, None);
    }
}
