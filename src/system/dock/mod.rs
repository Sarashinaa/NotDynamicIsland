//! Windows Native Dock Engine: Config, Taskbar Pin Auto-Import, Safe Auto-Hide,
//! High-Res 64x64 Icon Cache, Running Window Grouping, and Lock-Free App Activation.

use std::collections::HashMap;
use std::fs;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};

use windows::Win32::Foundation::{
    BOOL, COLORREF, CloseHandle, HANDLE, HWND, LPARAM, RECT, SIZE, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants,
    UIA_InvokePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_A,
    VK_B, VK_CONTROL, VK_D, VK_LWIN, VK_N, VK_O, VK_R, VK_RETURN, VK_S, VK_SPACE, VK_VOLUME_DOWN,
    VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, FrameworkInputPane, IFrameworkInputPane,
    IShellItem, IShellItemImageFactory, IShellLinkW, SHAppBarMessage, SHCreateItemFromParsingName,
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW, SHLoadIndirectString,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SIIGBF_BIGGERSIZEOK,
    SIIGBF_ICONONLY, ShellExecuteW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CopyIcon, DestroyIcon, EnumChildWindows, EnumWindows, FindWindowExW,
    FindWindowW, GCLP_HICON, GCLP_HICONSM, GW_HWNDPREV, GW_OWNER, GWL_EXSTYLE, GWL_STYLE,
    GetClassLongPtrW, GetClassNameW, GetClientRect, GetDesktopWindow, GetForegroundWindow,
    GetIconInfo, GetWindow, GetWindowLongPtrW, GetWindowLongW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, HICON, HWND_TOPMOST, ICONINFO, IsIconic, IsWindowVisible, IsZoomed,
    LWA_ALPHA, MSG, PM_NOREMOVE, PeekMessageW, PostMessageW, SC_TASKLIST, SMTO_ABORTIFHUNG,
    SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync,
    SwitchToThisWindow, WM_CLOSE, WM_GETICON, WM_SYSCOMMAND, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_VISIBLE,
};
use windows::core::{Interface, PCWSTR, PWSTR, w};

#[link(name = "powrprof")]
unsafe extern "system" {
    fn SetSuspendState(hibernate: u8, force: u8, wakeup_events_disabled: u8) -> u8;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetApplicationUserModelId(
        hprocess: HANDLE,
        application_user_model_id_length: *mut u32,
        application_user_model_id: *mut u16,
    ) -> i32;

    fn LoadLibraryExW(lp_lib_file_name: PCWSTR, h_file: HANDLE, dw_flags: u32) -> isize;

    fn FreeLibrary(h_lib_module: isize) -> BOOL;

    fn EnumResourceNamesW(
        h_module: isize,
        lp_type: PCWSTR,
        lp_enum_func: Option<unsafe extern "system" fn(isize, PCWSTR, PCWSTR, LPARAM) -> BOOL>,
        l_param: LPARAM,
    ) -> BOOL;

    fn FindResourceW(h_module: isize, lp_name: PCWSTR, lp_type: PCWSTR) -> isize;

    fn LoadResource(h_module: isize, h_res_info: isize) -> isize;

    fn LockResource(h_res_data: isize) -> *const core::ffi::c_void;

    fn SizeofResource(h_module: isize, h_res_info: isize) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PrivateExtractIconsW(
        sz_file_name: PCWSTR,
        n_icon_index: i32,
        cx_icon: i32,
        cy_icon: i32,
        phicon: *mut HICON,
        piconid: *mut u32,
        n_icons: u32,
        flags: u32,
    ) -> u32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromIDList(
        pidl: *const core::ffi::c_void,
        riid: *const windows::core::GUID,
        ppv: *mut *mut core::ffi::c_void,
    ) -> windows::core::HRESULT;

    fn SHGetPropertyStoreForWindow(
        hwnd: HWND,
        riid: *const windows::core::GUID,
        ppv: *mut *mut core::ffi::c_void,
    ) -> windows::core::HRESULT;
}

unsafe fn create_shell_item_from_pidl(pidl: &[u8]) -> Option<IShellItem> {
    let mut ppv: *mut core::ffi::c_void = null_mut();
    let hr =
        unsafe { SHCreateItemFromIDList(pidl.as_ptr() as *const _, &IShellItem::IID, &mut ppv) };
    if hr.is_ok() && !ppv.is_null() {
        Some(unsafe { IShellItem::from_raw(ppv) })
    } else {
        None
    }
}

pub const WM_APP_DOCK_SHELL_SYNC: u32 = crate::platform::messages::WM_APP_DOCK_SHELL_SYNC;
pub const WM_APP_TRAY_HIDDEN_STATE: u32 = crate::platform::messages::WM_APP_TRAY_HIDDEN_STATE;

const DEFAULT_ICON_SIZE_PX: u32 = 42;
const CURRENT_DOCK_SCHEMA_VERSION: u32 = 2;
const MAX_CACHED_ICONS: usize = 32;

const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

static TASKBAR_STATE_MODIFIED: AtomicBool = AtomicBool::new(false);
static TASKBAR_HIDDEN_ACTIVE: AtomicBool = AtomicBool::new(false);
static TASKBAR_SUPPRESS_HIDE: AtomicBool = AtomicBool::new(false);
static TASKBAR_GHOST_ACTIVE: AtomicBool = AtomicBool::new(false);
static TASKBAR_GHOST_ORIG_EXSTYLE: AtomicIsize = AtomicIsize::new(0);
static SECONDARY_GHOST_MASKS: Mutex<Vec<(isize, isize)>> = Mutex::new(Vec::new());
static OVERFLOW_WATCH_GEN: AtomicU64 = AtomicU64::new(0);
static ORIGINAL_TASKBAR_AUTOHIDE: AtomicBool = AtomicBool::new(false);
static TASKBAR_HIDE_MUTEX: Mutex<()> = Mutex::new(());
static WATCHDOG_STOP_EVENT: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_DESIRED_AUTOHIDE: AtomicBool = AtomicBool::new(false);
static TASKBAR_ASYNC_PENDING: AtomicBool = AtomicBool::new(false);
static TRAY_HAS_HIDDEN_ICONS: AtomicBool = AtomicBool::new(true);
static TRAY_HIDDEN_PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static TRAY_HIDDEN_LAST_PROBE_MS: AtomicU64 = AtomicU64::new(0);
static VIRTUAL_KB_TOGGLE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct VirtualKbToggleGuard;

impl Drop for VirtualKbToggleGuard {
    fn drop(&mut self) {
        VIRTUAL_KB_TOGGLE_IN_FLIGHT.store(false, Ordering::Release);
    }
}

mod actions;
mod config;
mod icons;
mod matching;
mod pins;
mod scanner;
mod taskbar;
mod tray_bridge;
mod util;
mod watchdog;

#[cfg(test)]
mod tests;

pub use actions::*;
use actions::{send_key_combo, system32_tool};
pub use config::*;
pub use icons::*;
pub use matching::*;
pub use pins::*;
pub use scanner::*;
pub use taskbar::*;
pub use tray_bridge::*;
use util::*;
pub use watchdog::*;
