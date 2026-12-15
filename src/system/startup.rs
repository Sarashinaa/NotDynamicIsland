//! Windows Auto-Start Manager (Standard Per-User HKCU\...\Run + StartupApproved Guard)
//!
//! Launches NotDynamicIsland automatically via standard Windows user logon startup
//! (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`) with zero UAC prompts,
//! zero admin requirements, and full Explorer/DWM readiness before launch.

use std::path::Path;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_EXPAND_SZ,
    REG_OPEN_CREATE_OPTIONS, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};

const RUN_SUBKEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const STARTUP_APPROVED_SUBKEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const VALUE_NAME: PCWSTR = w!("NotDynamicIsland");

fn strip_extended_prefix(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{}", unc)
    } else if let Some(stripped) = raw.strip_prefix("\\\\?\\") {
        stripped.to_string()
    } else {
        raw.to_string()
    }
}

/// Formats an executable path as a safely quoted Windows `Run` registry command.
pub(crate) fn format_startup_command(exe_path: &Path) -> Option<String> {
    let raw = exe_path.to_str()?;
    if raw.is_empty()
        || raw.contains('\0')
        || raw.contains('\r')
        || raw.contains('\n')
        || raw.contains('"')
    {
        return None;
    }
    let cleaned = strip_extended_prefix(raw);
    if cleaned.is_empty() {
        return None;
    }
    Some(format!("\"{}\"", cleaned))
}

/// Extracts the executable path portion from a quoted or unquoted `Run` registry command.
pub(crate) fn extract_exe_from_command(cmd: &str) -> String {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return rest[..end].to_string();
        }
        return rest.to_string();
    }
    trimmed
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string()
}

/// Checks Windows `StartupApproved\Run` binary flags (odd low bit in byte 0 means disabled).
pub(crate) fn is_startup_approved_disabled(raw: &[u8]) -> bool {
    !raw.is_empty() && (raw[0] & 0x01) != 0
}

/// Detects startup entries disabled by third-party Windows startup managers (e.g. `NORUN_` prefix).
pub(crate) fn is_run_command_disabled_by_manager(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    trimmed.is_empty() || trimmed.starts_with("NORUN_")
}

fn query_run_value() -> Option<String> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut byte_len: u32 = 0;
        let query_len = RegQueryValueExW(
            hkey,
            VALUE_NAME,
            None,
            Some(&mut reg_type),
            None,
            Some(&mut byte_len),
        );
        if query_len != ERROR_SUCCESS
            || byte_len < 2
            || byte_len > 65536
            || (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ)
        {
            let _ = RegCloseKey(hkey);
            return None;
        }

        let u16_len = (byte_len as usize).div_ceil(2);
        let mut buf = vec![0u16; u16_len];
        let mut actual_bytes = (u16_len * 2) as u32;
        let res = RegQueryValueExW(
            hkey,
            VALUE_NAME,
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut actual_bytes),
        );
        let _ = RegCloseKey(hkey);
        if res != ERROR_SUCCESS {
            return None;
        }

        let valid_u16 = ((actual_bytes as usize) / 2).min(buf.len());
        let nul_pos = buf[..valid_u16]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(valid_u16);
        let decoded = String::from_utf16_lossy(&buf[..nul_pos]).trim().to_string();
        if decoded.is_empty() {
            None
        } else {
            Some(decoded)
        }
    }
}

fn is_disabled_in_startup_approved() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED_SUBKEY,
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut buf = [0u8; 32];
        let mut byte_len = buf.len() as u32;
        let res = RegQueryValueExW(
            hkey,
            VALUE_NAME,
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        );
        let _ = RegCloseKey(hkey);
        if res != ERROR_SUCCESS || reg_type != REG_BINARY {
            return false;
        }
        let n = (byte_len as usize).min(buf.len());
        is_startup_approved_disabled(&buf[..n])
    }
}

fn clear_startup_approved_override() {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED_SUBKEY,
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(hkey, VALUE_NAME);
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Returns `true` when NotDynamicIsland auto-start is active in `HKCU\...\Run` and not disabled.
pub fn is_auto_start_enabled() -> bool {
    query_run_value().is_some_and(|v| !is_run_command_disabled_by_manager(&v))
        && !is_disabled_in_startup_approved()
}

/// Enables or disables automatic launch at Windows sign-in via `HKCU\...\Run`.
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Failed to locate executable path: {e}"))?;
        let cmd = format_startup_command(&exe_path)
            .ok_or_else(|| "Executable path contains unsupported characters".to_string())?;
        let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };

        unsafe {
            let mut hkey = HKEY::default();
            let create_res = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                RUN_SUBKEY,
                0,
                None,
                REG_OPEN_CREATE_OPTIONS(REG_OPTION_NON_VOLATILE.0),
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            );
            if create_res != ERROR_SUCCESS {
                return Err(format!("Failed to open HKCU Run key ({:?})", create_res));
            }
            let set_res = RegSetValueExW(hkey, VALUE_NAME, 0, REG_SZ, Some(bytes));
            let _ = RegCloseKey(hkey);
            if set_res != ERROR_SUCCESS {
                return Err(format!("Failed to write startup entry ({:?})", set_res));
            }
        }
        clear_startup_approved_override();
        Ok(())
    } else {
        unsafe {
            let mut hkey = HKEY::default();
            let open_res =
                RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_SET_VALUE, &mut hkey);
            if open_res == ERROR_SUCCESS {
                let del_res = RegDeleteValueW(hkey, VALUE_NAME);
                let _ = RegCloseKey(hkey);
                if del_res != ERROR_SUCCESS && del_res != ERROR_FILE_NOT_FOUND {
                    return Err(format!("Failed to remove startup entry ({:?})", del_res));
                }
            } else if open_res != ERROR_FILE_NOT_FOUND {
                return Err(format!("Failed to open HKCU Run key ({:?})", open_res));
            }
        }
        clear_startup_approved_override();
        Ok(())
    }
}

/// Silently updates the stored HKCU `Run` path if auto-start is active and the binary moved.
pub fn refresh_auto_start_path_if_enabled() {
    if !is_auto_start_enabled() {
        return;
    }
    let Some(existing_cmd) = query_run_value() else {
        return;
    };
    let Ok(cur_exe) = std::env::current_exe() else {
        return;
    };
    let Some(cur_str) = cur_exe.to_str() else {
        return;
    };
    let cur_clean = strip_extended_prefix(cur_str);
    let existing_exe = extract_exe_from_command(&existing_cmd);
    if !existing_exe.eq_ignore_ascii_case(&cur_clean) {
        let _ = set_auto_start(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_format_startup_command() {
        assert_eq!(
            format_startup_command(Path::new(r"C:\Program Files\NotDynamicIsland\app.exe")),
            Some(r#""C:\Program Files\NotDynamicIsland\app.exe""#.to_string())
        );
        assert_eq!(
            format_startup_command(Path::new(r"\\?\C:\Users\Test\not_dynamic_island.exe")),
            Some(r#""C:\Users\Test\not_dynamic_island.exe""#.to_string())
        );
        assert_eq!(
            format_startup_command(Path::new(r"\\?\UNC\server\share\app.exe")),
            Some(r#""\\server\share\app.exe""#.to_string())
        );
        assert_eq!(format_startup_command(&PathBuf::new()), None);
        assert_eq!(
            format_startup_command(Path::new("C:\\bad\"quote\\app.exe")),
            None
        );
        assert_eq!(
            format_startup_command(Path::new("C:\\bad\nline\\app.exe")),
            None
        );
    }

    #[test]
    fn test_extract_exe_from_command() {
        assert_eq!(
            extract_exe_from_command(r#""C:\Program Files\App\not_dynamic_island.exe""#),
            r"C:\Program Files\App\not_dynamic_island.exe"
        );
        assert_eq!(
            extract_exe_from_command(r#"  "C:\Tools\My App\ndi.exe" --minimized  "#),
            r"C:\Tools\My App\ndi.exe"
        );
        assert_eq!(
            extract_exe_from_command(r"C:\Tools\ndi.exe --arg"),
            r"C:\Tools\ndi.exe"
        );
        assert_eq!(extract_exe_from_command("   "), "");
    }

    #[test]
    fn test_is_startup_approved_disabled() {
        assert!(!is_startup_approved_disabled(&[]));
        assert!(!is_startup_approved_disabled(&[0x02, 0x00, 0x00, 0x00]));
        assert!(!is_startup_approved_disabled(&[0x06, 0x00, 0x00, 0x00]));
        assert!(is_startup_approved_disabled(&[0x03, 0x00, 0x00, 0x00]));
        assert!(is_startup_approved_disabled(&[0x07, 0x01, 0x02, 0x03]));
    }

    #[test]
    fn test_is_run_command_disabled_by_manager() {
        assert!(is_run_command_disabled_by_manager(""));
        assert!(is_run_command_disabled_by_manager("   "));
        assert!(is_run_command_disabled_by_manager(
            r#"NORUN_"C:\Apps\not_dynamic_island.exe""#
        ));
        assert!(is_run_command_disabled_by_manager(
            r"  NORUN_C:\Apps\not_dynamic_island.exe"
        ));
        assert!(!is_run_command_disabled_by_manager(
            r#""C:\Apps\not_dynamic_island.exe""#
        ));
    }
}
