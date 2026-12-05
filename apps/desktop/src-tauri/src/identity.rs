use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceIdentity {
    pub public_key: String,
    pub fingerprint: String,
    pub key_path: String,
    pub algorithm: String,
}

fn identity_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("cannot resolve app data directory: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create app data directory: {e}"))?;
    Ok(dir.join("device_identity.key"))
}

#[cfg(windows)]
fn restrict_to_current_user(path: &Path) {
    // Defense in depth: the app data directory is already per-user (DPAPI-protected profile).
    // Additionally strip inherited ACLs and grant only the current user full control.
    if let Ok(user) = std::env::var("USERNAME") {
        let _ = std::process::Command::new("icacls")
            .arg(path)
            .arg("/inheritance:r")
            .arg("/grant:r")
            .arg(format!("{user}:F"))
            .output();
    }
}

#[cfg(not(windows))]
fn restrict_to_current_user(_path: &Path) {}

fn load_or_create_secret(path: &Path) -> Result<[u8; 32], String> {
    if path.exists() {
        let bytes = fs::read(path).map_err(|e| format!("cannot read device key: {e}"))?;
        if bytes.len() != 32 {
            return Err("device key file is corrupted".to_string());
        }
        let mut secret = [0u8; 32];
        secret.copy_from_slice(&bytes);
        return Ok(secret);
    }

    let mut secret = [0u8; 32];
    OsRng.fill_bytes(&mut secret);
    fs::write(path, secret).map_err(|e| format!("cannot persist device key: {e}"))?;
    restrict_to_current_user(path);
    Ok(secret)
}

#[tauri::command]
pub fn get_device_identity(app: AppHandle) -> Result<DeviceIdentity, String> {
    let path = identity_path(&app)?;
    let secret = load_or_create_secret(&path)?;
    let signing_key = SigningKey::from_bytes(&secret);
    let public_key = signing_key.verifying_key();

    let mut hasher = Sha256::new();
    hasher.update(public_key.as_bytes());
    let fingerprint = hex::encode(hasher.finalize());

    Ok(DeviceIdentity {
        public_key: B64.encode(public_key.as_bytes()),
        fingerprint,
        key_path: path.to_string_lossy().to_string(),
        algorithm: "ed25519".to_string(),
    })
}
