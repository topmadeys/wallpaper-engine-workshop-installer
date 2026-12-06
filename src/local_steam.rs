//! Local Steam diagnostics.
//!
//! DepotDownloader can only obtain depot keys for an account that actually
//! owns Wallpaper Engine. When Steam returns `AccessDenied`, it is useful to
//! know which account owns the local installation. Steam records that account
//! as `LastOwner` in `steamapps/appmanifest_431960.acf`, and the account name
//! can be resolved through Steam's `config/loginusers.vdf`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::APP_ID;

/// Builds an actionable note about the Steam account that owns the local
/// Wallpaper Engine installation. Returns `None` if the manifest cannot be
/// found or parsed, in which case the caller simply omits the extra detail.
pub fn local_owner_note(myprojects_path: &Path) -> Option<String> {
    let owner = find_local_owner(myprojects_path)?;

    Some(match &owner.account_name {
        Some(account_name) => format!(
            "The local Wallpaper Engine installation was last owned by Steam account \
             `{account_name}` (SteamID {}). Use that account: family-shared licenses \
             normally do not grant workshop depot keys.",
            owner.steam_id
        ),
        None => format!(
            "The local Wallpaper Engine installation was last owned by SteamID {}. \
             Use the account with that SteamID: family-shared licenses normally do not \
             grant workshop depot keys.",
            owner.steam_id
        ),
    })
}

#[derive(Debug, PartialEq, Eq)]
struct LocalOwner {
    steam_id: String,
    account_name: Option<String>,
}

/// Reads the app manifest and, when possible, resolves the owner's account name.
fn find_local_owner(myprojects_path: &Path) -> Option<LocalOwner> {
    // <library>/steamapps/common/wallpaper_engine/projects/myprojects
    // ancestors: myprojects, projects, wallpaper_engine, common, steamapps
    let steamapps_directory = myprojects_path.ancestors().nth(4)?;
    let manifest_path = steamapps_directory.join(format!("appmanifest_{APP_ID}.acf"));
    let manifest = read_lossy(&manifest_path)?;

    let steam_id = extract_vdf_value(&manifest, "LastOwner")?;
    let steam_directory = steam_install_directory(&manifest);
    let account_name = steam_directory
        .and_then(|directory| read_lossy(&directory.join("config").join("loginusers.vdf")))
        .and_then(|login_users| account_name_for_steam_id(&login_users, &steam_id));

    Some(LocalOwner {
        steam_id,
        account_name,
    })
}

/// Steam stores escaped Windows paths inside the ACF.
fn steam_install_directory(manifest: &str) -> Option<PathBuf> {
    let launcher = extract_vdf_value(manifest, "LauncherPath")?;
    let unescaped = launcher.replace("\\\\", "\\");
    Path::new(&unescaped)
        .parent()
        .map(|directory| directory.to_path_buf())
}

/// Finds `"AccountName"` inside the block for one SteamID in loginusers.vdf.
fn account_name_for_steam_id(login_users: &str, steam_id: &str) -> Option<String> {
    let marker = format!("\"{steam_id}\"");
    let block_start = login_users.find(&marker)?;
    let after_marker = &login_users[block_start + marker.len()..];

    // loginusers.vdf blocks contain only scalar values, so the first closing
    // brace safely terminates the account block.
    let open_brace = after_marker.find('{')?;
    let block_body = &after_marker[open_brace + 1..];
    let close_brace = block_body.find('}')?;
    let block = &block_body[..close_brace];

    extract_vdf_value(block, "AccountName")
}

/// Minimal VDF reader for `"Key" "value"` lines. Handles arbitrary indentation
/// and tab/space separators, which is all the relevant Steam files use.
fn extract_vdf_value(contents: &str, key: &str) -> Option<String> {
    let quoted_key = format!("\"{key}\"");

    for line in contents.lines() {
        let line = line.trim();
        let remainder = match line.strip_prefix(&quoted_key) {
            Some(remainder) => remainder.trim_start(),
            None => continue,
        };
        let value = remainder.strip_prefix('"')?;
        let end = value.find('"')?;
        return Some(value[..end].to_string());
    }

    None
}

/// Steam files are mostly UTF-8, but persona names can contain bytes from the
/// active Windows code page. Losing a persona name is preferable to failing
/// the whole diagnostic.
fn read_lossy(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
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
            "wallpaper_local_steam_test_{label}_{}_{}",
            std::process::id(),
            unique
        ))
    }

    #[test]
    fn extracts_vdf_values() {
        let text = "\"AppState\"\n{\n\t\"LastOwner\"\t\t\"76561199699818515\"\n}\n";
        assert_eq!(
            extract_vdf_value(text, "LastOwner").as_deref(),
            Some("76561199699818515")
        );
        assert_eq!(extract_vdf_value(text, "Missing"), None);
    }

    #[test]
    fn resolves_owner_account_from_real_layout() {
        let root = unique_temp_path("owner");
        let steam_directory = root.join("Steam");
        let steamapps = root.join("SteamLibrary").join("steamapps");
        let myprojects = steamapps
            .join("common")
            .join("wallpaper_engine")
            .join("projects")
            .join("myprojects");
        fs::create_dir_all(&myprojects).unwrap();
        fs::create_dir_all(steam_directory.join("config")).unwrap();

        let launcher = steam_directory.join("steam.exe");
        let escaped_launcher = launcher.display().to_string().replace('\\', "\\\\");
        fs::write(
            steamapps.join("appmanifest_431960.acf"),
            format!(
                "\"AppState\"\n{{\n\t\"LastOwner\"\t\t\"76561199699818515\"\n\t\"LauncherPath\"\t\t\"{escaped_launcher}\"\n}}\n"
            ),
        )
        .unwrap();

        fs::write(
            steam_directory.join("config").join("loginusers.vdf"),
            "\"users\"\n{\n\t\"76561199699818515\"\n\t{\n\t\t\"AccountName\"\t\t\"batse_pesho\"\n\t\t\"PersonaName\"\t\t\"Karci2k\"\n\t}\n}\n",
        )
        .unwrap();

        let note = local_owner_note(&myprojects).unwrap();
        assert!(note.contains("batse_pesho"));
        assert!(note.contains("76561199699818515"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_manifest_returns_none() {
        let root = unique_temp_path("missing");
        let myprojects = root
            .join("steamapps")
            .join("common")
            .join("wallpaper_engine")
            .join("projects")
            .join("myprojects");
        fs::create_dir_all(&myprojects).unwrap();

        assert_eq!(local_owner_note(&myprojects), None);

        let _ = fs::remove_dir_all(&root);
    }
}
