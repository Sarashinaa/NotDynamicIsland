//! Environment-aware directory resolution outside the repository and CWD.

use std::fs;
use std::path::PathBuf;

pub const APP_DIR_NAME: &str = "NotDynamicIsland";

/// Resolves `%APPDATA%\NotDynamicIsland`, falling back to `%TEMP%\NotDynamicIsland`.
/// Never falls back to the current working directory.
pub fn app_data_dir() -> PathBuf {
    let dir = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR_NAME);
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Resolves `%LOCALAPPDATA%\NotDynamicIsland`, falling back to `%TEMP%\NotDynamicIsland`.
/// Never falls back to the current working directory.
pub fn local_app_data_dir() -> PathBuf {
    let dir = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR_NAME);
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Resolves a file path inside `%APPDATA%\NotDynamicIsland`.
pub fn config_file(name: &str) -> PathBuf {
    app_data_dir().join(name)
}

/// Resolves Windows `%SystemRoot%` (or `%windir%`).
pub fn system_root_dir() -> PathBuf {
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}
