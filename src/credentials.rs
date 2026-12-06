//! Steam password storage outside `config.toml`.
//!
//! On Windows the password lives in Credential Manager, encrypted at rest by
//! DPAPI and scoped to the current user. `config.toml` remains the fallback
//! for machines where the credential store is unavailable.

use anyhow::{Context, Result};

const SERVICE: &str = "wallpaper-workshop-installer";

/// Reads the stored password for a Steam account, if there is one.
pub fn stored_password(username: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let entry = keyring::Entry::new(SERVICE, username).ok()?;
        entry
            .get_password()
            .ok()
            .filter(|password| !password.is_empty())
    }
    #[cfg(not(windows))]
    {
        let _ = username;
        None
    }
}

/// Stores the password for a Steam account in the OS credential store.
pub fn save_password(username: &str, password: &str) -> Result<()> {
    #[cfg(windows)]
    {
        let entry = keyring::Entry::new(SERVICE, username)
            .context("could not open Windows Credential Manager")?;
        entry
            .set_password(password)
            .context("could not store the Steam password in Windows Credential Manager")?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (username, password);
        anyhow::bail!("credential storage is only implemented on Windows");
    }
}
