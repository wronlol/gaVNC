use anyhow::{Context, Result};
use keyring::Entry;
use uuid::Uuid;

const SERVICE_NAME: &str = "gaVNC-vnc-viewer";

/// Stores a VNC password securely in Windows Credential Manager keyed by profile UUID.
pub fn save_password(profile_id: Uuid, password: &str) -> Result<()> {
    let entry = Entry::new(SERVICE_NAME, &profile_id.to_string())
        .context("Failed to create keyring entry")?;
    entry
        .set_password(password)
        .context("Failed to store password in Windows Credential Manager")?;
    Ok(())
}

/// Retrieves a saved VNC password from Windows Credential Manager.
pub fn load_password(profile_id: Uuid) -> Option<String> {
    let entry = Entry::new(SERVICE_NAME, &profile_id.to_string()).ok()?;
    entry.get_password().ok()
}

/// Deletes a saved VNC password from Windows Credential Manager.
pub fn delete_password(profile_id: Uuid) {
    if let Ok(entry) = Entry::new(SERVICE_NAME, &profile_id.to_string()) {
        let _ = entry.delete_credential();
    }
}
