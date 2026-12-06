//! Wallpaper Engine Workshop Installer.
//!
//! Downloads one or more Steam Workshop wallpapers with DepotDownloaderMod,
//! reads each project's title, and installs it into Wallpaper Engine's
//! `projects/myprojects` folder.

#![forbid(unsafe_code)]

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use colored::Colorize;
use wallpaper_workshop_installer::config::AppConfig;
use wallpaper_workshop_installer::downloader::{Credentials, Downloader};
use wallpaper_workshop_installer::{config, downloader, installer, local_steam, workshop};

mod logging;

const PROGRAM_NAME: &str = "Wallpaper Workshop Installer";

fn main() {
    if let Err(error) = run() {
        print_error_chain(&error);
        process::exit(1);
    }
}

fn run() -> Result<()> {
    logging::init(Path::new("."));
    let arguments = CliArguments::parse(std::env::args().skip(1))?;

    if arguments.help {
        print_help();
        return Ok(());
    }
    if arguments.version {
        println!("{PROGRAM_NAME} {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    print_banner();

    let config_path = match arguments.config_path {
        Some(path) => absolutize(&path)?,
        None => absolutize(&config::default_config_path())?,
    };
    let config = config::load_or_initialize(&config_path)?;

    // Command-line credentials override the config as a pair. Mixing a CLI
    // username with a configured password could silently use another account,
    // so either both come from the command line or both come from the config.
    let using_cli_credentials = arguments.username.is_some() || arguments.password.is_some();
    let credentials = if using_cli_credentials {
        Credentials::new(arguments.username, arguments.password)?
    } else {
        Credentials::new(config.username.clone(), config.password.clone())?
    };

    print_configuration(&config, &credentials);

    // This is only used to turn Steam's opaque AccessDenied error into an
    // actionable message that names the local installation's owning account.
    let local_owner_note = local_steam::local_owner_note(&config.myprojects_path);
    let downloader = Downloader::new(config.depot_downloader_path.clone(), local_owner_note);
    prompt_loop(&downloader, &config, &credentials)
}

/// Interactive URL/ID loop. Runtime errors for one item are reported and the
/// loop continues, so a failed item does not terminate a batch of downloads.
fn prompt_loop(
    downloader: &Downloader,
    config: &AppConfig,
    credentials: &Credentials,
) -> Result<()> {
    let started_at = Instant::now();
    let mut installed = 0_u32;
    let mut failed = 0_u32;
    let mut position = 0_u32;

    println!(
        "{}",
        "Paste a Workshop link or ID. Type 'help' for commands, 'exit' to quit.".dimmed()
    );

    loop {
        print!("\n{} ", "workshop>".cyan().bold());
        io::stdout()
            .flush()
            .context("failed to flush the input prompt to the console")?;

        let mut input = String::new();
        let read = io::stdin()
            .read_line(&mut input)
            .context("failed to read from the console")?;

        // EOF (for example, piped input ending without "exit") is a clean quit.
        if read == 0 {
            println!();
            break;
        }

        let input = input.trim();
        if input.is_empty() {
            continue;
        }
        if input.eq_ignore_ascii_case("exit")
            || input.eq_ignore_ascii_case("quit")
            || input.eq_ignore_ascii_case("q")
        {
            break;
        }
        if input.eq_ignore_ascii_case("help") || input == "?" {
            print_help();
            continue;
        }

        match workshop::extract_workshop_id(input) {
            Some(workshop_id) => {
                position = position.saturating_add(1);
                if let Err(error) =
                    process_item(downloader, config, credentials, &workshop_id, position)
                {
                    failed = failed.saturating_add(1);
                    print_error_chain(&error);
                } else {
                    installed = installed.saturating_add(1);
                }
            }
            None => {
                println!(
                    "{}",
                    "Could not find a Workshop ID in that input.\n\
                     Paste a URL like https://steamcommunity.com/sharedfiles/filedetails/?id=123456789\n\
                     or a numeric ID like 123456789."
                        .yellow()
                );
            }
        }
    }

    println!();
    println!(
        "{} {} installed, {} failed, {} elapsed.",
        "Session:".bold().cyan(),
        installed,
        failed,
        format_elapsed(started_at.elapsed())
    );
    println!("{}", "Goodbye.".green());
    Ok(())
}

fn format_elapsed(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3_600 {
        format!("{}m {}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {}m", seconds / 3_600, (seconds % 3_600) / 60)
    }
}

/// Runs one complete download-and-install cycle, always cleaning the staging
/// folder afterwards, whether the cycle succeeded or failed.
fn process_item(
    downloader: &Downloader,
    config: &AppConfig,
    credentials: &Credentials,
    workshop_id: &str,
    position: u32,
) -> Result<()> {
    let staging = downloader::staging_path(workshop_id)?;

    println!();
    println!(
        "{} {}",
        format!("[{position}]").dimmed(),
        format!("Workshop item {workshop_id}").bold()
    );
    println!(
        "    {} {}",
        "staging".dimmed(),
        staging.display().to_string().dimmed()
    );

    // A previous interrupted run can leave a partial staging folder. Clear it
    // so DepotDownloaderMod starts from a known state.
    match fs::remove_dir_all(&staging) {
        Ok(()) => println!(
            "    {} Removed a leftover staging folder from an earlier run",
            "note".yellow()
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| {
                format!(
                    "could not remove the stale staging folder `{}`; close any program using it and retry",
                    staging.display()
                )
            });
        }
    }

    let result = download_and_install(downloader, config, credentials, workshop_id, &staging);

    // Required cleanup on failure; also removes the empty `steamapps` skeleton
    // left behind after a successful move.
    if let Err(error) = installer::cleanup_staging_directory(&staging) {
        eprintln!(
            "{} could not remove the staging folder `{}`: {error}",
            "warning:".yellow().bold(),
            staging.display()
        );
    }

    let (title, target) = result?;
    println!(
        "\n{} \"{}\"",
        "Installed".green().bold(),
        title.green().bold()
    );
    println!(
        "  {} {}",
        "folder".dimmed(),
        target.display().to_string().green()
    );
    Ok(())
}

fn download_and_install(
    downloader: &Downloader,
    config: &AppConfig,
    credentials: &Credentials,
    workshop_id: &str,
    staging: &Path,
) -> Result<(String, PathBuf)> {
    println!(
        "    {} {}",
        "step".cyan(),
        "Downloading with DepotDownloaderMod".yellow()
    );
    let options = downloader::DownloadOptions {
        observer: Some(Arc::new(logging::FileObserver)),
        ..Default::default()
    };
    downloader.download_with_options(workshop_id, staging, credentials, &options)?;

    println!("    {} {}", "step".cyan(), "Reading project.json".yellow());
    let project_json = installer::find_project_json(staging, workshop_id)?;
    let project_directory = project_json.parent().with_context(|| {
        format!(
            "could not determine the project folder for `{}`",
            project_json.display()
        )
    })?;

    let title = installer::read_title(&project_json)?;
    let safe_title = match title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
    {
        Some(title) => installer::sanitize_title(title),
        None => installer::fallback_title(workshop_id),
    };

    // Print the sanitized value: Steam titles could contain terminal control
    // characters, and the sanitized value is what gets stored.
    let display_title = safe_title.clone();
    println!("    {} {}", "title".dimmed(), display_title.cyan());

    let target = installer::install_target(&config.myprojects_path, &safe_title, workshop_id);
    println!(
        "    {} {}",
        "target".dimmed(),
        target.display().to_string().yellow()
    );

    installer::install(project_directory, &target)?;
    logging::out(&format!(
        "installed {} -> {}",
        display_title,
        target.display()
    ));
    Ok((display_title, target))
}

fn print_configuration(config: &AppConfig, credentials: &Credentials) {
    let label = |text: &str| format!("{text:<14}").cyan().bold();

    println!("{} {}", label("Config:"), config.source_path.display());
    println!(
        "{} {}",
        label("Downloader:"),
        config.depot_downloader_path.display()
    );
    println!(
        "{} {}",
        label("myprojects:"),
        config.myprojects_path.display()
    );

    match (&credentials.username, &credentials.password) {
        (Some(username), Some(_)) => println!(
            "{} {} {}",
            label("Steam account:"),
            username,
            "(password configured)".dimmed()
        ),
        (Some(username), None) => println!(
            "{} {} {}",
            label("Steam account:"),
            username,
            "(password will be requested)".dimmed()
        ),
        (None, _) => println!(
            "{} {}",
            label("Steam account:"),
            "anonymous (paid apps may reject this)".dimmed()
        ),
    }
    println!();
}

fn print_banner() {
    let rule = "=".repeat(72);
    println!("{}", rule.cyan());
    println!(
        "  {} {}",
        PROGRAM_NAME.bold().cyan(),
        format!("v{}", env!("CARGO_PKG_VERSION")).dimmed()
    );
    println!(
        "{}",
        "  Download Steam Workshop wallpapers into Wallpaper Engine".cyan()
    );
    println!("{}", rule.cyan());
    println!();
}

fn print_help() {
    println!(
        "{PROGRAM_NAME} {version}

Download Steam Workshop wallpapers with DepotDownloaderMod and install them
into Wallpaper Engine's projects/myprojects folder.

USAGE:
    wallpaper-workshop-installer [OPTIONS]

OPTIONS:
    -c, --config <PATH>      Use a specific config.toml instead of the default
    -u, --username <NAME>    Steam username (overrides config.toml)
    -p, --password <PASS>    Steam password (overrides config.toml)
    -h, --help               Print this help text
    -V, --version            Print the program version

INTERACTIVE INPUT:
    Paste a full Workshop URL or a numeric published-file ID. Commands:
    'help' or '?' shows this text; 'exit', 'quit', or 'q' stops.

EXAMPLES:
    wallpaper-workshop-installer
    wallpaper-workshop-installer --username my_account
    wallpaper-workshop-installer --config D:/Tools/config.toml

CONFIG:
    On first run, a config.toml is created next to the executable (or in the
    current directory if one already exists there). Relative paths inside it
    are resolved from the config file's folder.

NOTES:
    Wallpaper Engine is a paid app. Steam generally rejects anonymous downloads
    of its depots, so use an account that owns Wallpaper Engine. Passing a
    password as a command-line argument can expose it to other local processes;
    prefer the interactive prompt or the config file.
",
        version = env!("CARGO_PKG_VERSION")
    );
}

fn print_error_chain(error: &anyhow::Error) {
    eprintln!("{} {}", "ERROR:".red().bold(), error);
    logging::err(&format!("ERROR: {error}"));

    let mut causes = error.chain().skip(1).peekable();
    if causes.peek().is_some() {
        eprintln!("{}", "Caused by:".yellow().bold());
        logging::err("Caused by:");
        for cause in causes {
            eprintln!("  {} {cause}", "-".yellow());
            logging::err(&format!("  {cause}"));
        }
    }
}

fn absolutize(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        let current_directory =
            std::env::current_dir().context("could not determine the current working directory")?;
        Ok(current_directory.join(path))
    }
}

/// Small hand-written parser so the program stays within the requested
/// dependency set. Supports `--flag value` and `--flag=value` forms.
struct CliArguments {
    config_path: Option<PathBuf>,
    username: Option<String>,
    password: Option<String>,
    help: bool,
    version: bool,
}

impl CliArguments {
    fn parse(arguments: impl Iterator<Item = String>) -> Result<Self> {
        let mut parsed = Self {
            config_path: None,
            username: None,
            password: None,
            help: false,
            version: false,
        };

        let mut arguments = arguments;
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "-h" | "--help" => parsed.help = true,
                "-V" | "--version" => parsed.version = true,
                "-c" | "--config" => {
                    parsed.config_path =
                        Some(PathBuf::from(take_value(&mut arguments, "--config")?));
                }
                "-u" | "--username" => {
                    parsed.username = Some(take_value(&mut arguments, "--username")?);
                }
                "-p" | "--password" => {
                    parsed.password = Some(take_value(&mut arguments, "--password")?);
                }
                _ if argument.starts_with("--config=") => {
                    let value = argument.trim_start_matches("--config=");
                    if value.is_empty() {
                        bail!("option `--config` requires a non-empty value");
                    }
                    parsed.config_path = Some(PathBuf::from(value));
                }
                _ if argument.starts_with("--username=") => {
                    parsed.username = Some(argument.trim_start_matches("--username=").to_string());
                }
                _ if argument.starts_with("--password=") => {
                    parsed.password = Some(argument.trim_start_matches("--password=").to_string());
                }
                _ => bail!(
                    "unknown command-line argument `{argument}`.\n\
                     Run `wallpaper-workshop-installer --help` to see the available options."
                ),
            }
        }

        Ok(parsed)
    }
}

fn take_value(arguments: &mut impl Iterator<Item = String>, flag: &str) -> Result<String> {
    arguments
        .next()
        .with_context(|| format!("option `{flag}` requires a value"))
}
