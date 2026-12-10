//! Locating downloaded project metadata, sanitizing titles, and installing the
//! staged wallpaper into Wallpaper Engine's `myprojects` directory.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{bail, Context, Result};
use colored::Colorize;
use serde::Deserialize;

/// Characters that Windows does not permit in file or directory names.
const ILLEGAL_WINDOWS_CHARACTERS: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Leaves comfortable headroom under the 255-character Windows path component
/// limit, including for titles made of surrogate-pair characters, and under the
/// traditional 260-character MAX_PATH limit.
const MAX_TITLE_CHARACTERS: usize = 100;

const FALLBACK_TITLE: &str = "Wallpaper";

/// Minimal view of Wallpaper Engine's project.json.
#[derive(Debug, Deserialize)]
struct ProjectMetadata {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    preview: Option<String>,
    #[serde(default)]
    workshopid: Option<serde_json::Value>,
}

/// Metadata the GUI needs for an installed wallpaper card.
#[derive(Debug, Clone, Default)]
pub struct ProjectInfo {
    pub title: Option<String>,
    /// Preview path from project.json, relative to the project folder.
    pub preview: Option<String>,
    pub workshop_id: Option<String>,
}

/// Finds the downloaded wallpaper's `project.json`.
///
/// DepotDownloader normally writes published files to:
/// `<staging>/steamapps/workshop/content/431960/<id>/project.json`
///
/// The direct `<staging>/<id>/project.json` layout is checked as well, and a
/// bounded recursive search acts as a safety net for alternate downloader
/// layouts. Errors are only returned when nothing usable is found.
pub fn find_project_json(staging: &Path, workshop_id: &str) -> Result<PathBuf> {
    if !staging.is_dir() {
        bail!(
            "staging directory `{}` does not exist; the download did not produce any files",
            staging.display()
        );
    }

    let direct = staging.join(workshop_id).join("project.json");
    if direct.is_file() {
        return Ok(direct);
    }

    let steam_layout = staging
        .join("steamapps")
        .join("workshop")
        .join("content")
        .join(crate::APP_ID.to_string())
        .join(workshop_id)
        .join("project.json");
    if steam_layout.is_file() {
        return Ok(steam_layout);
    }

    let mut found = Vec::new();
    collect_project_jsons(staging, 0, &mut found);

    if found.is_empty() {
        bail!(
            "download finished but no `project.json` was found under `{}`.\n\
             The item may not be a Wallpaper Engine wallpaper, or the download was incomplete.\n\
             If DepotDownloaderMod reported AccessDenied, sign in with a Steam account that owns \
             Wallpaper Engine (see username/password in config.toml).",
            staging.display()
        );
    }

    // Prefer the project whose path contains the workshop ID, then the
    // shallowest candidate. This avoids selecting an unrelated nested project.
    if let Some(matching) = found
        .iter()
        .find(|path| path_contains_component(path, workshop_id))
        .cloned()
    {
        return Ok(matching);
    }

    found.sort_by_key(|path| path.components().count());
    Ok(found.remove(0))
}

fn path_contains_component(path: &Path, expected: &str) -> bool {
    path.components()
        .any(|component| component.as_os_str().to_string_lossy() == expected)
}

/// Depth- and count-bounded search so malformed trees cannot hang the program.
fn collect_project_jsons(directory: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    const MAX_DEPTH: usize = 10;
    const MAX_CANDIDATES: usize = 32;

    if depth > MAX_DEPTH || found.len() >= MAX_CANDIDATES {
        return;
    }

    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let path = entry.path();

        if path
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.eq_ignore_ascii_case("project.json"))
            .unwrap_or(false)
            && path.is_file()
        {
            found.push(path.clone());
            if found.len() >= MAX_CANDIDATES {
                return;
            }
        }

        // file_type() does not follow symbolic links/reparse points, which
        // prevents accidental recursion through a junction.
        let is_directory = entry
            .file_type()
            .map(|file_type| file_type.is_dir())
            .unwrap_or(false);
        if is_directory {
            collect_project_jsons(&path, depth + 1, found);
        }
    }
}

/// Reads the fields the GUI uses from project.json.
pub fn read_project_info(project_json: &Path) -> Result<ProjectInfo> {
    // The file comes from downloaded workshop content, so never trust its size.
    const MAX_PROJECT_JSON_BYTES: u64 = 1024 * 1024;

    let file = fs::File::open(project_json)
        .with_context(|| format!("could not read `{}`", project_json.display()))?;
    let mut contents = String::new();
    file.take(MAX_PROJECT_JSON_BYTES + 1)
        .read_to_string(&mut contents)
        .with_context(|| format!("could not read `{}`", project_json.display()))?;
    if contents.len() as u64 > MAX_PROJECT_JSON_BYTES {
        bail!(
            "`{}` is larger than {MAX_PROJECT_JSON_BYTES} bytes; this does not look like a Wallpaper Engine project.json",
            project_json.display()
        );
    }

    // Some editors and generators write a UTF-8 BOM, which serde_json rejects.
    let contents = contents.strip_prefix('\u{feff}').unwrap_or(&contents);

    let metadata: ProjectMetadata = serde_json::from_str(contents).with_context(|| {
        format!(
            "could not parse `{}` as JSON; the downloaded project.json may be corrupt",
            project_json.display()
        )
    })?;

    let workshop_id = metadata.workshopid.and_then(|value| match value {
        serde_json::Value::String(value) => Some(value),
        serde_json::Value::Number(value) => Some(value.to_string()),
        _ => None,
    });

    Ok(ProjectInfo {
        title: metadata.title,
        preview: metadata.preview,
        workshop_id,
    })
}

/// Reads the `title` field from project.json. A missing title is allowed and
/// is converted to the fallback name by [`sanitize_title`].
pub fn read_title(project_json: &Path) -> Result<Option<String>> {
    Ok(read_project_info(project_json)?.title)
}

/// Produces a Windows-safe folder name from a wallpaper title.
///
/// Illegal characters are stripped, surrounding whitespace and trailing dots
/// are removed, control characters are discarded, and the result is limited to
/// [`MAX_TITLE_CHARACTERS`]. An empty result becomes `Wallpaper`.
pub fn sanitize_title(title: &str) -> String {
    let mut cleaned: String = title
        .chars()
        .filter(|character| {
            !ILLEGAL_WINDOWS_CHARACTERS.contains(character) && !character.is_control()
        })
        .collect();

    cleaned = cleaned.trim().to_string();
    cleaned = trim_trailing_dots_and_spaces(&cleaned);

    if cleaned.chars().count() > MAX_TITLE_CHARACTERS {
        cleaned = cleaned.chars().take(MAX_TITLE_CHARACTERS).collect();
        cleaned = trim_trailing_dots_and_spaces(&cleaned);
    }

    if cleaned.is_empty() {
        FALLBACK_TITLE.to_string()
    } else {
        if is_reserved_windows_name(&cleaned) {
            cleaned.insert(0, '_');
        }
        cleaned
    }
}

fn trim_trailing_dots_and_spaces(value: &str) -> String {
    value.trim_end_matches(['.', ' ']).to_string()
}

/// Windows cannot create folders named like a DOS device, so give those titles
/// a safe prefix instead of failing the install every time.
fn is_reserved_windows_name(value: &str) -> bool {
    let stem = value
        .split('.')
        .next()
        .unwrap_or(value)
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0')
}

/// Builds the install folder shared by the CLI and the GUI. The workshop ID
/// keeps two wallpapers with the same title from replacing each other.
pub fn install_target(myprojects: &Path, title: &str, workshop_id: &str) -> PathBuf {
    myprojects.join(format!("{}_{}", sanitize_title(title), workshop_id))
}

/// Title used when project.json has no usable title. Both frontends call this
/// so the same workshop item always becomes the same folder name.
pub fn fallback_title(workshop_id: &str) -> String {
    format!("Workshop item {workshop_id}")
}

/// Installs a staged project folder as `target`.
///
/// The new copy is completed in a temporary sibling first. Only then is an
/// existing target removed, so a failed or interrupted copy can never destroy
/// a working installation.
pub fn install(project_directory: &Path, target: &Path) -> Result<()> {
    if !project_directory.is_dir() {
        bail!(
            "staged project folder `{}` does not exist or is not a directory",
            project_directory.display()
        );
    }

    let parent = target.parent().with_context(|| {
        format!(
            "installation target `{}` has no parent directory",
            target.display()
        )
    })?;
    fs::create_dir_all(parent).with_context(|| {
        format!(
            "could not create the myprojects directory `{}`",
            parent.display()
        )
    })?;

    sweep_stale_install_temp(parent);

    let folder_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| FALLBACK_TITLE.to_string());
    let staged = parent.join(format!(".{folder_name}.installing-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staged);
    let _ = fs::remove_file(&staged);

    if let Err(error) = move_into_place(project_directory, &staged) {
        let _ = fs::remove_dir_all(&staged);
        return Err(error);
    }

    if let Err(error) = swap_into_place(&staged, target) {
        let _ = fs::remove_dir_all(&staged);
        return Err(error);
    }

    Ok(())
}

/// Moves the completed copy into place. An existing installation is first
/// renamed aside, so a failed final rename can restore it instead of leaving
/// the user without a wallpaper.
fn swap_into_place(staged: &Path, target: &Path) -> Result<()> {
    let parent = target.parent().with_context(|| {
        format!(
            "installation target `{}` has no parent directory",
            target.display()
        )
    })?;
    let folder_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| FALLBACK_TITLE.to_string());
    let backup = parent.join(format!(".{folder_name}.replaced-{}", std::process::id()));

    let existed = fs::symlink_metadata(target).is_ok();
    if existed {
        println!(
            "{}",
            format!(
                "Replacing the existing installation at `{}`...",
                target.display()
            )
            .yellow()
        );
        let _ = fs::remove_dir_all(&backup);
        let _ = fs::remove_file(&backup);
        fs::rename(target, &backup).with_context(|| {
            format!(
                "could not move the existing installation `{}` aside",
                target.display()
            )
        })?;
    }

    match fs::rename(staged, target) {
        Ok(()) => {
            if existed {
                let _ = remove_existing_target(&backup);
            }
            Ok(())
        }
        Err(error) => {
            if existed {
                if let Err(restore_error) = fs::rename(&backup, target) {
                    return Err(error).with_context(|| {
                        format!(
                            "could not move the completed installation `{}` into place at `{}`; \
                             the previous installation is preserved at `{}`, but restoring it failed: \
                             {restore_error}",
                            staged.display(),
                            target.display(),
                            backup.display()
                        )
                    });
                }
            }
            Err(error).with_context(|| {
                format!(
                    "could not move the completed installation `{}` into place at `{}`",
                    staged.display(),
                    target.display()
                )
            })
        }
    }
}

/// Removes half-written install folders left by a killed process. A day is old
/// enough that no live install can own the folder.
fn sweep_stale_install_temp(parent: &Path) {
    const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_replaced = name.contains(".replaced-");
        if !name.starts_with('.') || !(name.contains(".installing-") || is_replaced) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        let Ok(age) = SystemTime::now().duration_since(modified) else {
            continue;
        };
        // A failed restore leaves the only copy in the backup; keep it longer.
        let max_age = if is_replaced {
            Duration::from_secs(7 * 24 * 60 * 60)
        } else {
            MAX_AGE
        };
        if age > max_age {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Moves a folder to a sibling destination, falling back to a recursive copy
/// when the source and destination are on different filesystems.
fn move_into_place(source: &Path, destination: &Path) -> Result<()> {
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            println!(
                "{}",
                format!(
                    "Direct move failed ({rename_error}); copying across filesystems instead..."
                )
                .yellow()
            );

            if let Err(copy_error) = copy_directory_recursive(source, destination, 0) {
                return Err(copy_error).with_context(|| {
                    format!(
                        "direct move failed ({rename_error}) and copying `{}` to `{}` also failed",
                        source.display(),
                        destination.display()
                    )
                });
            }

            if let Err(remove_error) = fs::remove_dir_all(source) {
                eprintln!(
                    "{} installed successfully, but the staging folder `{}` could not be removed: {remove_error}",
                    "warning:".yellow().bold(),
                    source.display()
                );
            }

            Ok(())
        }
    }
}

fn remove_existing_target(target: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(target)
        .with_context(|| format!("could not inspect existing target `{}`", target.display()))?;

    if metadata.is_dir() {
        fs::remove_dir_all(target)
            .with_context(|| format!("could not remove existing folder `{}`", target.display()))
    } else {
        fs::remove_file(target)
            .with_context(|| format!("could not remove existing file `{}`", target.display()))
    }
}

/// Recursive copy used only for the cross-filesystem fallback.
fn copy_directory_recursive(source: &Path, destination: &Path, depth: usize) -> Result<()> {
    const MAX_COPY_DEPTH: usize = 64;

    if depth > MAX_COPY_DEPTH {
        bail!(
            "directory tree is deeper than {MAX_COPY_DEPTH} levels while copying `{}`",
            source.display()
        );
    }

    fs::create_dir_all(destination).with_context(|| {
        format!(
            "could not create destination directory `{}`",
            destination.display()
        )
    })?;

    let entries = fs::read_dir(source)
        .with_context(|| format!("could not list source directory `{}`", source.display()))?;

    for entry in entries {
        let entry =
            entry.with_context(|| format!("could not read an entry in `{}`", source.display()))?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());

        // metadata() follows symlinks; workshop content is normally plain files
        // and directories, but following a file symlink is still reasonable.
        let metadata = fs::metadata(&source_path)
            .with_context(|| format!("could not inspect `{}`", source_path.display()))?;

        if metadata.is_dir() {
            copy_directory_recursive(&source_path, &destination_path, depth + 1)?;
        } else if metadata.is_file() {
            fs::copy(&source_path, &destination_path).with_context(|| {
                format!(
                    "could not copy `{}` to `{}`",
                    source_path.display(),
                    destination_path.display()
                )
            })?;
        } else {
            bail!(
                "unsupported file type in downloaded content: `{}`",
                source_path.display()
            );
        }
    }

    Ok(())
}

/// Removes a staging folder. Callers decide how to report the failure.
pub fn cleanup_staging_directory(staging: &Path) -> io::Result<()> {
    match fs::remove_dir_all(staging) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_path(label: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after the epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "wallpaper_installer_test_{label}_{}_{}",
            std::process::id(),
            unique
        ))
    }

    #[test]
    fn strips_illegal_characters() {
        assert_eq!(sanitize_title("My: Wall\\paper? *\"<>|"), "My Wallpaper");
        assert_eq!(sanitize_title("A/B:C*D?E\"F<G>H|I"), "ABCDEFGHI");
    }

    #[test]
    fn trims_and_falls_back() {
        assert_eq!(sanitize_title("   "), "Wallpaper");
        assert_eq!(sanitize_title("///"), "Wallpaper");
        assert_eq!(sanitize_title(".."), "Wallpaper");
        assert_eq!(sanitize_title("  Hello World.  "), "Hello World");
    }

    #[test]
    fn removes_control_characters() {
        assert_eq!(sanitize_title("Line\nBreak\tTitle"), "LineBreakTitle");
    }

    #[test]
    fn truncates_unicode_safely() {
        let title = "é".repeat(MAX_TITLE_CHARACTERS + 20);
        let sanitized = sanitize_title(&title);
        assert_eq!(sanitized.chars().count(), MAX_TITLE_CHARACTERS);
        assert!(sanitized.chars().all(|character| character == 'é'));
    }

    #[test]
    fn avoids_reserved_device_names() {
        assert_eq!(sanitize_title("CON"), "_CON");
        assert_eq!(sanitize_title("nul.avi"), "_nul.avi");
        assert_eq!(sanitize_title("COM1"), "_COM1");
        assert_eq!(sanitize_title("COM0"), "COM0");
        assert_eq!(sanitize_title("Console"), "Console");
    }

    #[test]
    fn install_target_keeps_same_title_apart() {
        let base = Path::new("D:/myprojects");
        assert_eq!(
            install_target(base, "Sunset", "111"),
            PathBuf::from("D:/myprojects/Sunset_111")
        );
        assert_ne!(
            install_target(base, "Sunset", "111"),
            install_target(base, "Sunset", "222")
        );
    }

    #[test]
    fn rejects_oversized_project_json() {
        let directory = unique_temp_path("huge");
        fs::create_dir_all(&directory).unwrap();
        let project_json = directory.join("project.json");
        fs::write(&project_json, vec![b'x'; 1024 * 1024 + 1]).unwrap();

        assert!(read_title(&project_json).is_err());

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn reads_title_and_handles_bom() {
        let directory = unique_temp_path("title");
        fs::create_dir_all(&directory).unwrap();
        let project_json = directory.join("project.json");
        fs::write(
            &project_json,
            "\u{feff}{\"title\":\"Aurora\",\"type\":\"video\"}",
        )
        .unwrap();

        assert_eq!(
            read_title(&project_json).unwrap().as_deref(),
            Some("Aurora")
        );

        fs::write(&project_json, "{\"type\":\"video\"}").unwrap();
        assert_eq!(read_title(&project_json).unwrap(), None);

        fs::write(
            &project_json,
            "{\"title\":\"Aurora\",\"preview\":\"preview.jpg\",\"workshopid\":123}",
        )
        .unwrap();
        let info = read_project_info(&project_json).unwrap();
        assert_eq!(info.title.as_deref(), Some("Aurora"));
        assert_eq!(info.preview.as_deref(), Some("preview.jpg"));
        assert_eq!(info.workshop_id.as_deref(), Some("123"));

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn finds_nested_steam_workshop_layout() {
        let staging = unique_temp_path("find");
        let workshop_directory = staging
            .join("steamapps")
            .join("workshop")
            .join("content")
            .join("431960")
            .join("123456789");
        fs::create_dir_all(&workshop_directory).unwrap();
        fs::write(
            workshop_directory.join("project.json"),
            "{\"title\":\"Test\"}",
        )
        .unwrap();

        let found = find_project_json(&staging, "123456789").unwrap();
        assert_eq!(found, workshop_directory.join("project.json"));

        let _ = fs::remove_dir_all(&staging);
    }

    #[test]
    fn install_replaces_existing_target() {
        let root = unique_temp_path("install");
        let source = root.join("source");
        let target = root.join("target");
        fs::create_dir_all(source.join("assets")).unwrap();
        fs::write(source.join("project.json"), "{\"title\":\"New\"}").unwrap();
        fs::write(source.join("assets").join("preview.jpg"), "new").unwrap();

        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("old.txt"), "old").unwrap();

        install(&source, &target).unwrap();

        assert!(target.join("project.json").is_file());
        assert_eq!(
            fs::read_to_string(target.join("assets").join("preview.jpg")).unwrap(),
            "new"
        );
        assert!(!target.join("old.txt").exists());
        assert!(!source.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_swap_restores_the_existing_installation() {
        let root = unique_temp_path("swap");
        let target = root.join("Sunset_123");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("old.txt"), "old").unwrap();

        // A missing staged folder makes the final rename fail after the old
        // folder was moved aside.
        let result = swap_into_place(&root.join("missing-stage"), &target);

        assert!(result.is_err());
        assert_eq!(fs::read_to_string(target.join("old.txt")).unwrap(), "old");
        assert!(!root
            .join(format!(".Sunset_123.replaced-{}", std::process::id()))
            .exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn recursive_copy_preserves_nested_files() {
        let root = unique_temp_path("copy");
        let source = root.join("source");
        let destination = root.join("destination");
        fs::create_dir_all(source.join("a").join("b")).unwrap();
        fs::write(source.join("root.bin"), [1_u8, 2, 3]).unwrap();
        fs::write(source.join("a").join("b").join("deep.bin"), [4_u8, 5, 6]).unwrap();

        copy_directory_recursive(&source, &destination, 0).unwrap();

        assert_eq!(
            fs::read(destination.join("root.bin")).unwrap(),
            vec![1, 2, 3]
        );
        assert_eq!(
            fs::read(destination.join("a").join("b").join("deep.bin")).unwrap(),
            vec![4, 5, 6]
        );

        let _ = fs::remove_dir_all(&root);
    }
}
