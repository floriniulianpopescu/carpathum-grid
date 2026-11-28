//! Native side of the Carpathum Grid desktop app.
//!
//! The UI talks to the Carpathum API directly over HTTPS/WebSocket. Rust only
//! does what a webview shouldn't: it keeps the login session in a file that
//! only the current OS user can read, and shows native notifications (plugin).

use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

/// What we remember between launches. Never the password.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub server_url: String,
    pub email: String,
    pub refresh_token: String,
}

fn session_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("session.json"))
}

#[tauri::command]
fn load_session(app: AppHandle) -> Result<Option<Session>, String> {
    let path = session_path(&app)?;
    match fs::read_to_string(&path) {
        Ok(s) => Ok(serde_json::from_str(&s).ok()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
fn save_session(app: AppHandle, session: Session) -> Result<(), String> {
    let path = session_path(&app)?;
    let json = serde_json::to_string(&session).map_err(|e| e.to_string())?;
    write_private(&path, json.as_bytes()).map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_session(app: AppHandle) -> Result<(), String> {
    let path = session_path(&app)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// Write a file readable only by the current user (0600 on Unix).
fn write_private(path: &PathBuf, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(bytes)
    }
    #[cfg(not(unix))]
    {
        // On Windows the app data dir is already per-user.
        fs::write(path, bytes)
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            load_session,
            save_session,
            clear_session
        ])
        .run(tauri::generate_context!())
        .expect("error while running Carpathum Grid");
}
