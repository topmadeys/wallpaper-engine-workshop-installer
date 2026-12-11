//! Scanning and preview loading for Wallpaper Engine's myprojects folder.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use wallpaper_workshop_installer::installer;

/// One wallpaper folder found under myprojects.
#[derive(Debug, Clone)]
pub struct InstalledItem {
    pub path: PathBuf,
    pub title: String,
    pub workshop_id: Option<String>,
    pub preview: Option<PathBuf>,
    /// Folder content size, bounded walk. Zero when the folder cannot be read.
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
}

/// Lists installed wallpapers. Broken or unreadable project.json files still
/// appear so the user can open or delete their folder.
pub fn scan(myprojects: &Path) -> Result<Vec<InstalledItem>, String> {
    if !myprojects.is_dir() {
        return Err(format!(
            "`{}` is not a folder. Set the myprojects path in Settings.",
            myprojects.display()
        ));
    }

    let entries = fs::read_dir(myprojects)
        .map_err(|error| format!("Could not read `{}`: {error}", myprojects.display()))?;

    let mut items = Vec::new();
    for entry in entries.flatten() {
        let is_directory = entry
            .file_type()
            .map(|file_type| file_type.is_dir())
            .unwrap_or(false);
        if !is_directory {
            continue;
        }

        let path = entry.path();
        let folder_name = entry.file_name().to_string_lossy().into_owned();
        if folder_name.starts_with('.') {
            continue;
        }

        let project_json = path.join("project.json");
        if !project_json.is_file() {
            continue;
        }

        let info = installer::read_project_info(&project_json).unwrap_or_default();
        let title = info
            .title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| folder_name.clone());

        let workshop_id = info
            .workshop_id
            .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
            .or_else(|| workshop_id_from_folder(&folder_name));

        let preview = info
            .preview
            .as_deref()
            .and_then(|preview| safe_preview_path(&path, preview));

        let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok();
        let size_bytes = directory_size(&path, 0, &mut 0);

        items.push(InstalledItem {
            path,
            title,
            workshop_id,
            preview,
            size_bytes,
            modified,
        });
    }

    Ok(items)
}

/// Sums file sizes below `directory`. The walk is bounded so one enormous or
/// loop-linked folder cannot stall the scan; a cut-off size is still useful for
/// sorting, just not exact.
fn directory_size(directory: &Path, depth: u32, visited: &mut usize) -> u64 {
    const MAX_DEPTH: u32 = 6;
    const MAX_ENTRIES: usize = 20_000;

    if depth > MAX_DEPTH || *visited >= MAX_ENTRIES {
        return 0;
    }

    let Ok(entries) = fs::read_dir(directory) else {
        return 0;
    };

    let mut total = 0_u64;
    for entry in entries.flatten() {
        *visited += 1;
        if *visited >= MAX_ENTRIES {
            break;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            total = total.saturating_add(directory_size(&entry.path(), depth + 1, visited));
        } else if file_type.is_file() {
            total = total.saturating_add(entry.metadata().map(|meta| meta.len()).unwrap_or(0));
        }
    }
    total
}

fn workshop_id_from_folder(folder_name: &str) -> Option<String> {
    let (_, suffix) = folder_name.rsplit_once('_')?;
    (!suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit())).then(|| suffix.to_string())
}

/// project.json comes from downloaded content. Only accept a plain relative
/// path so it cannot point outside the wallpaper folder.
fn safe_preview_path(project_directory: &Path, preview: &str) -> Option<PathBuf> {
    let relative = Path::new(preview);
    if relative
        .components()
        .any(|component| !matches!(component, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }

    let full = project_directory.join(relative);
    full.is_file().then_some(full)
}

/// Resolves the preview image for an installed folder without scanning the
/// whole library. Used by history thumbnails.
pub fn preview_for_folder(folder: &Path) -> Option<PathBuf> {
    let info = installer::read_project_info(&folder.join("project.json")).ok()?;
    info.preview
        .as_deref()
        .and_then(|preview| safe_preview_path(folder, preview))
}

/// Loads and center-crops a preview into a square texture.
///
/// Preview paths come from downloaded Workshop content, so cap both the file
/// size and the decoded dimensions before allocating anything.
pub fn load_preview_texture(context: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    const MAX_PREVIEW_BYTES: u64 = 32 * 1024 * 1024;
    const MAX_PREVIEW_DIMENSION: u32 = 8192;

    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_PREVIEW_BYTES {
        return None;
    }

    let bytes = fs::read(path).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PREVIEW_DIMENSION);
    limits.max_image_height = Some(MAX_PREVIEW_DIMENSION);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let image = image.resize_to_fill(256, 256, image::imageops::FilterType::Triangle);
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];

    Some(context.load_texture(
        format!("installed-preview:{}", path.display()),
        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
        egui::TextureOptions::LINEAR,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(label: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after the epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "wallpaper_installed_test_{label}_{}_{}",
            std::process::id(),
            unique
        ))
    }

    #[test]
    fn scans_installed_project_metadata() {
        let root = temp_root("scan");
        let project = root.join("Sunset_123456789");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join("preview.jpg"), b"not decoded by scan").unwrap();
        fs::write(
            project.join("project.json"),
            r#"{"title":"Sunset","preview":"preview.jpg","workshopid":"123456789"}"#,
        )
        .unwrap();

        let items = scan(&root).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Sunset");
        assert_eq!(items[0].workshop_id.as_deref(), Some("123456789"));
        assert_eq!(items[0].preview, Some(project.join("preview.jpg")));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_preview_paths_outside_project() {
        let root = temp_root("escape");
        let project = root.join("Broken_1");
        fs::create_dir_all(&project).unwrap();
        fs::write(
            project.join("project.json"),
            r#"{"title":"Broken","preview":"../../secret.jpg"}"#,
        )
        .unwrap();

        let items = scan(&root).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Broken");
        assert_eq!(items[0].preview, None);

        let _ = fs::remove_dir_all(&root);
    }
}
