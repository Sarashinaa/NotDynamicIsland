//! Shared Win32 RAII wrappers, string conversions, registry helpers, process queries, and clipboard helpers.

use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, GlobalFree, HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Registry::{
    HKEY, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{PCWSTR, PWSTR};

const CF_UNICODETEXT: u32 = 13;

/// Converts a UTF-8 string into a NUL-terminated UTF-16 buffer for Win32 `*W` APIs.
pub fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Strips Windows extended-length path prefix (`\\?\`), preserving UNC semantics for `\\?\UNC\`.
pub fn strip_extended_prefix(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

/// Strips a case-insensitive ASCII prefix from `s`, returning the remainder sliced safely on UTF-8 boundaries.
pub fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let p_len = prefix.len();
    if s.len() < p_len || !s.is_char_boundary(p_len) {
        return None;
    }
    if s[..p_len].eq_ignore_ascii_case(prefix) {
        Some(&s[p_len..])
    } else {
        None
    }
}

/// Strips a case-insensitive ASCII suffix from `s`, returning the prefix sliced safely on UTF-8 boundaries.
pub fn strip_suffix_ascii_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let s_len = suffix.len();
    if s.len() < s_len {
        return None;
    }
    let cut = s.len() - s_len;
    if !s.is_char_boundary(cut) {
        return None;
    }
    if s[cut..].eq_ignore_ascii_case(suffix) {
        Some(&s[..cut])
    } else {
        None
    }
}

/// RAII wrapper for a Win32 kernel `HANDLE` closed via `CloseHandle`.
pub struct OwnedHandle(pub HANDLE);

impl OwnedHandle {
    pub fn from_valid(handle: HANDLE) -> Option<Self> {
        if handle.0.is_null() || handle.is_invalid() {
            None
        } else {
            Some(Self(handle))
        }
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.0.is_null() && !self.0.is_invalid() {
            // SAFETY: `OwnedHandle` exclusively owns this valid kernel handle.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// RAII wrapper for a Win32 Registry key (`HKEY`) closed via `RegCloseKey`.
pub struct RegKeyGuard(pub HKEY);

impl RegKeyGuard {
    pub fn open_read(root: HKEY, subkey: &str) -> Option<Self> {
        let subkey_w = to_wide_null(subkey);
        let mut hkey = HKEY::default();
        // SAFETY: `subkey_w` is NUL-terminated and `hkey` is valid stack storage.
        let res = unsafe { RegOpenKeyExW(root, PCWSTR(subkey_w.as_ptr()), 0, KEY_READ, &mut hkey) };
        if res == ERROR_SUCCESS && !hkey.is_invalid() {
            Some(Self(hkey))
        } else {
            None
        }
    }

    pub fn query_dword(&self, value_name: &str) -> Option<u32> {
        let name_w = to_wide_null(value_name);
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut raw: u32 = 0;
        let mut byte_len = size_of::<u32>() as u32;
        // SAFETY: `name_w` is NUL-terminated; output buffer holds exactly `size_of::<u32>()` bytes.
        let res = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(name_w.as_ptr()),
                None,
                Some(&mut reg_type),
                Some(&mut raw as *mut u32 as *mut u8),
                Some(&mut byte_len),
            )
        };
        if res == ERROR_SUCCESS && reg_type == REG_DWORD && byte_len == size_of::<u32>() as u32 {
            Some(raw)
        } else {
            None
        }
    }
}

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `RegKeyGuard` exclusively owns this opened `HKEY`.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

/// Convenience helper for reading a `REG_DWORD` value.
pub fn read_reg_dword(root: HKEY, subkey: &str, value_name: &str) -> Option<u32> {
    RegKeyGuard::open_read(root, subkey)?.query_dword(value_name)
}

/// Queries the full Win32 executable path for `pid` using `PROCESS_QUERY_LIMITED_INFORMATION`.
pub fn query_process_image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: Standard Win32 read-only process handle query, closed by `OwnedHandle`.
    let handle = OwnedHandle::from_valid(unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?
    })?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` is valid writable UTF-16 storage of length `len`.
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
    };
    if !ok || len == 0 {
        return None;
    }
    let valid_len = (len as usize).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..valid_len]))
}

/// Copies UTF-8 text to the Windows clipboard as `CF_UNICODETEXT`.
/// Properly frees `HGLOBAL` on lock or `SetClipboardData` failure and returns actual success.
pub fn copy_text_to_clipboard(text: &str) -> bool {
    let utf16 = to_wide_null(text);
    let byte_len = utf16.len() * size_of::<u16>();

    // SAFETY: Clipboard open/empty/set/close sequence is paired; HGLOBAL is freed on any failure path.
    unsafe {
        if OpenClipboard(HWND(null_mut())).is_err() {
            return false;
        }
        let _ = EmptyClipboard();

        let hglobal = match GlobalAlloc(GHND, byte_len) {
            Ok(h) if !h.0.is_null() => h,
            _ => {
                let _ = CloseClipboard();
                return false;
            }
        };

        let ptr = GlobalLock(hglobal) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(hglobal);
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr() as *const u8, ptr, byte_len);
        let _ = GlobalUnlock(hglobal);

        let set_ok = SetClipboardData(CF_UNICODETEXT, HANDLE(hglobal.0)).is_ok();
        if !set_ok {
            let _ = GlobalFree(hglobal);
        }
        let _ = CloseClipboard();
        set_ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_wide_null(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    #[test]
    fn test_strip_extended_prefix() {
        assert_eq!(
            strip_extended_prefix(r"\\?\C:\App\app.exe"),
            r"C:\App\app.exe"
        );
        assert_eq!(
            strip_extended_prefix(r"\\?\UNC\server\share\file.txt"),
            r"\\server\share\file.txt"
        );
        assert_eq!(
            strip_extended_prefix(r"C:\Normal\path.exe"),
            r"C:\Normal\path.exe"
        );
    }

    #[test]
    fn test_strip_ascii_ci_utf8_safe() {
        assert_eq!(
            strip_prefix_ascii_ci("TODO: buy milk", "todo: "),
            Some("buy milk")
        );
        assert_eq!(strip_prefix_ascii_ci("İstanbul", "is"), None);
        assert_eq!(
            strip_suffix_ascii_ci("buy milk PLS", " pls"),
            Some("buy milk")
        );
        assert_eq!(strip_suffix_ascii_ci("x pl\u{017F}", " pls"), None);
    }

    #[test]
    fn test_wide_null_roundtrip() {
        let w = to_wide_null("hello");
        assert_eq!(w.last(), Some(&0));
        assert_eq!(from_wide_null(&w), "hello");
    }
}
