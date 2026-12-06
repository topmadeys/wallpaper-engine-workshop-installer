//! First-launch shortcut creation.
//!
//! Windows shortcut (.lnk) files are made through the shell's COM interface,
//! driven by a short PowerShell command. That avoids linking a COM crate for a
//! one-time action and resolves the real Desktop and Start menu folders even
//! when OneDrive has redirected them.

use std::path::PathBuf;
use std::process::{Command, Stdio};

const SHORTCUT_NAME: &str = "Wallpaper Workshop.lnk";

/// Creates the requested shortcuts and returns the paths written.
/// At least one of `desktop` and `start_menu` must be true.
pub fn create_shortcuts(desktop: bool, start_menu: bool) -> Result<Vec<PathBuf>, String> {
    if !desktop && !start_menu {
        return Ok(Vec::new());
    }

    let exe = std::env::current_exe()
        .map_err(|error| format!("Could not locate the running executable: {error}"))?;
    let directory = exe
        .parent()
        .ok_or_else(|| "The running executable has no parent folder.".to_string())?;
    let exe = quote(&exe.display().to_string());
    let directory = quote(&directory.display().to_string());

    let mut script = String::from(
        "$ErrorActionPreference = 'Stop'\n$shell = New-Object -ComObject WScript.Shell\n",
    );

    for (enabled, folder, label) in [
        (desktop, "Desktop", "Desktop"),
        (start_menu, "Programs", "Start menu"),
    ] {
        if !enabled {
            continue;
        }
        script.push_str(&format!(
            concat!(
                "$folder = [Environment]::GetFolderPath('{folder}')\n",
                "if ([string]::IsNullOrEmpty($folder)) {{ throw '{label} folder not found.' }}\n",
                "$link = $shell.CreateShortcut((Join-Path $folder '{name}'))\n",
                "$link.TargetPath = '{exe}'\n",
                "$link.WorkingDirectory = '{directory}'\n",
                "$link.IconLocation = '{exe},0'\n",
                "$link.Description = 'Wallpaper Workshop'\n",
                "$link.Save()\n",
                "Write-Output $link.FullName\n"
            ),
            folder = folder,
            label = label,
            name = SHORTCUT_NAME,
            exe = exe,
            directory = directory
        ));
    }

    let mut command = Command::new("powershell.exe");
    command
        .arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-Command")
        .arg(&script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let output = command
        .output()
        .map_err(|error| format!("Could not run PowerShell: {error}"))?;

    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = detail.trim();
        let detail = if detail.is_empty() {
            "no error detail"
        } else {
            detail
        };
        return Err(format!("Could not create the shortcut: {detail}"));
    }

    let created = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .collect::<Vec<_>>();

    if created.is_empty() {
        return Err("PowerShell reported success but no shortcut file appeared.".to_string());
    }

    Ok(created)
}

fn quote(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_single_quotes() {
        assert_eq!(quote("O'Brien"), "O''Brien");
        assert_eq!(quote("C:\\Games\\"), "C:\\Games\\");
    }

    #[test]
    #[ignore = "creates real shortcuts on the current desktop and Start menu"]
    fn creates_and_removes_real_shortcuts() {
        let created = create_shortcuts(true, true).expect("shortcuts should be created");
        assert_eq!(created.len(), 2);
        for path in &created {
            assert!(path.is_file());
            std::fs::remove_file(path).unwrap();
        }
    }
}
