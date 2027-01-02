//! Privacy-aware clipboard reader honoring password-manager ignore markers.
use super::*;

pub(super) unsafe fn read_wide_from_hglobal(
    hglobal: windows::Win32::Foundation::HGLOBAL,
) -> Option<String> {
    let byte_len = unsafe { windows::Win32::System::Memory::GlobalSize(hglobal) };
    if byte_len < 2 {
        return None;
    }
    let max_units = (byte_len / 2).min(65536);
    let ptr = unsafe { windows::Win32::System::Memory::GlobalLock(hglobal) } as *const u16;
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while len < max_units && unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
        .trim()
        .to_string();
    let _ = unsafe { windows::Win32::System::Memory::GlobalUnlock(hglobal) };
    if text.is_empty() { None } else { Some(text) }
}

pub(super) unsafe fn is_clipboard_sensitive(hwnd: HWND) -> bool {
    use std::sync::OnceLock;
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;

    static CF_EXCLUDE: OnceLock<u32> = OnceLock::new();
    static CF_IGNORE: OnceLock<u32> = OnceLock::new();
    static CF_HISTORY: OnceLock<u32> = OnceLock::new();

    let cf_excl = *CF_EXCLUDE.get_or_init(|| unsafe {
        RegisterClipboardFormatW(windows::core::w!(
            "ExcludeClipboardContentFromMonitorProcessing"
        ))
    });
    if cf_excl != 0 && unsafe { IsClipboardFormatAvailable(cf_excl) }.is_ok() {
        return true;
    }

    let cf_ign = *CF_IGNORE.get_or_init(|| unsafe {
        RegisterClipboardFormatW(windows::core::w!("Clipboard Viewer Ignore"))
    });
    if cf_ign != 0 && unsafe { IsClipboardFormatAvailable(cf_ign) }.is_ok() {
        return true;
    }

    let cf_hist = *CF_HISTORY.get_or_init(|| unsafe {
        RegisterClipboardFormatW(windows::core::w!("CanIncludeInClipboardHistory"))
    });
    if cf_hist != 0
        && unsafe { IsClipboardFormatAvailable(cf_hist) }.is_ok()
        && unsafe { OpenClipboard(hwnd) }.is_ok()
    {
        let mut blocked = false;
        if let Ok(hdata) = unsafe { GetClipboardData(cf_hist) } {
            let hglobal = windows::Win32::Foundation::HGLOBAL(hdata.0);
            if unsafe { windows::Win32::System::Memory::GlobalSize(hglobal) } >= 4 {
                let ptr =
                    unsafe { windows::Win32::System::Memory::GlobalLock(hglobal) } as *const u32;
                if !ptr.is_null() {
                    if unsafe { *ptr } == 0 {
                        blocked = true;
                    }
                    let _ = unsafe { windows::Win32::System::Memory::GlobalUnlock(hglobal) };
                }
            }
        }
        let _ = unsafe { CloseClipboard() };
        if blocked {
            return true;
        }
    }
    false
}

pub(super) fn read_clipboard_unicode_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd).is_ok() {
            let mut result = None;
            if let Ok(hdata) = GetClipboardData(13) {
                result = read_wide_from_hglobal(windows::Win32::Foundation::HGLOBAL(hdata.0));
            }
            let _ = CloseClipboard();
            result
        } else {
            None
        }
    }
}
