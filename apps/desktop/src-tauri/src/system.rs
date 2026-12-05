use keyring::Entry;
use serde::Serialize;

const SERVICE: &str = "YourRemote";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub platform: String,
    pub os_version: String,
    pub hostname: String,
    pub app_version: String,
    pub arch: String,
}

#[tauri::command]
pub fn get_system_info() -> SystemInfo {
    let hostname = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown-host".to_string());

    let os_version = std::env::var("OS")
        .or_else(|_| std::env::var("OS_VERSION"))
        .unwrap_or_else(|_| std::env::consts::OS.to_string());

    SystemInfo {
        platform: std::env::consts::OS.to_string(),
        os_version,
        hostname,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        arch: std::env::consts::ARCH.to_string(),
    }
}

fn entry(key: &str) -> Result<Entry, String> {
    Entry::new(SERVICE, key).map_err(|e| format!("keyring unavailable: {e}"))
}

/// Store a secret in the Windows Credential Manager (or platform keyring).
#[tauri::command]
pub fn secure_store_set(key: String, value: String) -> Result<(), String> {
    entry(&key)?
        .set_password(&value)
        .map_err(|e| format!("cannot store secret: {e}"))
}

/// Read a secret without ever exposing it to logs.
#[tauri::command]
pub fn secure_store_get(key: String) -> Result<Option<String>, String> {
    match entry(&key)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("cannot read secret: {e}")),
    }
}

#[tauri::command]
pub fn secure_store_delete(key: String) -> Result<(), String> {
    match entry(&key)?.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("cannot delete secret: {e}")),
    }
}
