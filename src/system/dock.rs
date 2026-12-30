//! Windows Native Dock Engine: Config, Taskbar Pin Auto-Import, Safe Auto-Hide,
//! High-Res 64x64 Icon Cache, Running Window Grouping, and Lock-Free App Activation.

use std::collections::HashMap;
use std::fs;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::Mutex;

use windows::core::{w, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, CloseHandle, COLORREF, HANDLE, HWND, LPARAM, RECT, SIZE, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
    STGM_READ,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};
use windows::Win32::System::Threading::{
    CreateEventW, OpenProcess, QueryFullProcessImageNameW, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject, INFINITE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_A,
    VK_B, VK_CONTROL, VK_D, VK_LWIN, VK_N, VK_O, VK_R, VK_RETURN, VK_S, VK_SPACE,
    VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants,
    UIA_InvokePatternId,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
use windows::Win32::UI::Shell::{
    FrameworkInputPane, IFrameworkInputPane, IShellItem, IShellItemImageFactory, IShellLinkW,
    SHAppBarMessage, SHCreateItemFromParsingName, SHGetFileInfoW, SHLoadIndirectString,
    ShellExecuteW, ShellLink, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHFILEINFOW,
    SHGFI_ICON, SHGFI_LARGEICON, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH,
    SIGDN_NORMALDISPLAY, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CopyIcon, DestroyIcon, EnumChildWindows, EnumWindows, FindWindowExW,
    FindWindowW, GetClassLongPtrW, GetClassNameW, GetClientRect, GetDesktopWindow,
    GetForegroundWindow, GetIconInfo, GetWindow, GetWindowLongPtrW, GetWindowLongW, GetWindowRect,
    GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, PeekMessageW, PostMessageW,
    SendMessageTimeoutW, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW,
    SetWindowPos, ShowWindowAsync, SwitchToThisWindow, GCLP_HICON, GCLP_HICONSM, GWL_EXSTYLE,
    GWL_STYLE, GW_HWNDPREV, GW_OWNER, HICON, HWND_TOPMOST, ICONINFO, LWA_ALPHA, MSG, PM_NOREMOVE,
    SC_TASKLIST, SMTO_ABORTIFHUNG, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SW_SHOWNOACTIVATE,
    WM_CLOSE, WM_GETICON, WM_SYSCOMMAND, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_VISIBLE,
};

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

    fn LoadLibraryExW(
        lp_lib_file_name: PCWSTR,
        h_file: HANDLE,
        dw_flags: u32,
    ) -> isize;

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
    let hr = unsafe { SHCreateItemFromIDList(pidl.as_ptr() as *const _, &IShellItem::IID, &mut ppv) };
    if hr.is_ok() && !ppv.is_null() {
        Some(unsafe { IShellItem::from_raw(ppv) })
    } else {
        None
    }
}

pub const WM_APP_DOCK_SHELL_SYNC: u32 = 0x8025;
pub const WM_APP_TRAY_HIDDEN_STATE: u32 = 0x8033;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedDockApp {
    pub name: String,
    pub target_path: String,
    pub resolved_exe: String,
    pub args: String,
    pub icon_path: String,
    pub icon_index: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockConfig {
    pub schema_version: u32,
    pub enabled: bool,
    pub show_system_tray: bool,
    pub tray_use_24h: bool,
    pub smart_autohide: bool,
    pub magnification: bool,
    pub show_in_screenshots: bool,
    pub icon_size_px: u32,
    pub pinned_apps: Vec<PinnedDockApp>,
    config_path: PathBuf,
    loaded_from_disk: bool,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_DOCK_SCHEMA_VERSION,
            enabled: false, // Disabled by default on fresh install
            show_system_tray: true,
            tray_use_24h: false,
            smart_autohide: true,
            magnification: true,
            show_in_screenshots: true,
            icon_size_px: DEFAULT_ICON_SIZE_PX,
            pinned_apps: Vec::new(),
            config_path: resolve_dock_config_path(),
            loaded_from_disk: false,
        }
    }
}

pub fn resolve_dock_config_path() -> PathBuf {
    let base = std::env::var("APPDATA")
        .or_else(|_| std::env::var("LOCALAPPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .unwrap_or_else(|| PathBuf::from("."))
        });
    base.join("NotDynamicIsland").join("dock_config.json")
}

impl DockConfig {
    pub fn load() -> Self {
        Self::load_from_path(resolve_dock_config_path())
    }

    pub fn load_from_path(path: PathBuf) -> Self {
        if let Ok(raw) = fs::read_to_string(&path) {
            let mut cfg = Self::parse_json(&raw);
            cfg.config_path = path;
            cfg.loaded_from_disk = true;
            if cfg.schema_version < CURRENT_DOCK_SCHEMA_VERSION {
                cfg.schema_version = CURRENT_DOCK_SCHEMA_VERSION;
                if cfg.enabled || !cfg.pinned_apps.is_empty() {
                    let imported = import_windows_taskbar_pins();
                    if !imported.is_empty() {
                        cfg.pinned_apps = imported;
                    }
                    cfg.save();
                }
            }
            return cfg;
        }
        Self {
            config_path: path,
            ..Self::default()
        }
    }

    pub fn ensure_default_pins_if_needed(&mut self) -> bool {
        if !self.loaded_from_disk && self.pinned_apps.is_empty() {
            self.pinned_apps = import_windows_taskbar_pins();
            self.loaded_from_disk = true;
            self.save();
            return true;
        }
        false
    }

    pub fn reimport_windows_pins(&mut self) {
        let imported = import_windows_taskbar_pins();
        if !imported.is_empty() {
            self.pinned_apps = imported;
            self.save();
        }
    }

    pub fn save(&self) {
        if let Some(parent) = self.config_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&self.config_path, self.serialize_json());
    }

    pub fn add_pinned_path(&mut self, path: &Path) -> bool {
        let app = if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            resolve_lnk_to_pinned(path)
        } else {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "exe" | "bat" | "cmd" | "url" | "appref-ms") {
                return false;
            }
            let target = sanitize_single_line(&path.to_string_lossy());
            if target.is_empty() {
                return false;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(sanitize_single_line)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "App".to_string());
            Some(PinnedDockApp {
                name,
                resolved_exe: normalize_exe_key(&target),
                target_path: target.clone(),
                args: String::new(),
                icon_path: target,
                icon_index: 0,
            })
        };

        let Some(app) = app else {
            return false;
        };

        if self.is_already_pinned(&app) {
            return false;
        }
        self.pinned_apps.push(app);
        self.save();
        true
    }

    pub fn add_pinned_app_from_running(&mut self, exe_path: &str, title: &str) -> bool {
        let clean_exe = sanitize_single_line(exe_path);
        if clean_exe.is_empty() {
            return false;
        }
        let lower = clean_exe.to_ascii_lowercase();
        let is_shell_target =
            lower.starts_with("shell:appsfolder\\") || lower.starts_with("ms-settings:");
        if !is_shell_target && !Path::new(&clean_exe).exists() {
            return false;
        }
        let app = if is_shell_target {
            let name = sanitize_single_line(title);
            let name = if name.is_empty() {
                "App".to_string()
            } else {
                name
            };
            let resolved_exe = infer_uwp_exe_hint(&name, &clean_exe);
            PinnedDockApp {
                name,
                resolved_exe,
                target_path: clean_exe.clone(),
                args: String::new(),
                icon_path: clean_exe,
                icon_index: 0,
            }
        } else {
            let friendly = friendly_name_from_exe(&clean_exe, title);
            PinnedDockApp {
                name: friendly,
                resolved_exe: normalize_exe_key(&clean_exe),
                target_path: clean_exe.clone(),
                args: String::new(),
                icon_path: clean_exe,
                icon_index: 0,
            }
        };
        if self.is_already_pinned(&app) {
            return false;
        }
        self.pinned_apps.push(app);
        self.save();
        true
    }

    pub fn unpin_app(&mut self, index: usize) -> bool {
        if index < self.pinned_apps.len() {
            self.pinned_apps.remove(index);
            self.save();
            true
        } else {
            false
        }
    }

    pub fn swap_pinned_in_memory(&mut self, a: usize, b: usize) -> bool {
        if a < self.pinned_apps.len() && b < self.pinned_apps.len() && a != b {
            self.pinned_apps.swap(a, b);
            true
        } else {
            false
        }
    }

    fn is_already_pinned(&self, candidate: &PinnedDockApp) -> bool {
        let cand_target = candidate.target_path.to_ascii_lowercase();
        let cand_args = candidate.args.to_ascii_lowercase();
        let cand_exe = candidate.resolved_exe.to_ascii_lowercase();
        self.pinned_apps.iter().any(|existing| {
            let same_target =
                existing.target_path.to_ascii_lowercase() == cand_target && existing.args.to_ascii_lowercase() == cand_args;
            let same_exe_no_args = !cand_exe.is_empty()
                && existing.resolved_exe.to_ascii_lowercase() == cand_exe
                && existing.args.is_empty()
                && cand_args.is_empty();
            same_target || same_exe_no_args
        })
    }

    pub fn serialize_json(&self) -> String {
        let mut out = String::from("{\n");
        out.push_str(&format!("  \"schema_version\": {},\n", CURRENT_DOCK_SCHEMA_VERSION));
        out.push_str(&format!("  \"enabled\": {},\n", self.enabled));
        out.push_str(&format!("  \"show_system_tray\": {},\n", self.show_system_tray));
        out.push_str(&format!("  \"tray_use_24h\": {},\n", self.tray_use_24h));
        out.push_str(&format!("  \"smart_autohide\": {},\n", self.smart_autohide));
        out.push_str(&format!("  \"magnification\": {},\n", self.magnification));
        out.push_str(&format!("  \"show_in_screenshots\": {},\n", self.show_in_screenshots));
        out.push_str(&format!("  \"icon_size_px\": {},\n", self.icon_size_px));
        out.push_str("  \"pinned_apps\": [");
        for (i, app) in self.pinned_apps.iter().enumerate() {
            if i == 0 {
                out.push('\n');
            }
            out.push_str("    {\n");
            out.push_str(&format!("      \"name\": \"{}\",\n", escape_json_str(&app.name)));
            out.push_str(&format!(
                "      \"target_path\": \"{}\",\n",
                escape_json_str(&app.target_path)
            ));
            out.push_str(&format!(
                "      \"resolved_exe\": \"{}\",\n",
                escape_json_str(&app.resolved_exe)
            ));
            out.push_str(&format!("      \"args\": \"{}\",\n", escape_json_str(&app.args)));
            out.push_str(&format!(
                "      \"icon_path\": \"{}\",\n",
                escape_json_str(&app.icon_path)
            ));
            out.push_str(&format!("      \"icon_index\": {}\n", app.icon_index));
            if i + 1 < self.pinned_apps.len() {
                out.push_str("    },\n");
            } else {
                out.push_str("    }\n  ");
            }
        }
        out.push_str("]\n}\n");
        out
    }

    pub fn parse_json(raw: &str) -> Self {
        let mut cfg = Self::default();
        cfg.schema_version = extract_top_level_i32(raw, "schema_version")
            .map(|v| v.max(1) as u32)
            .unwrap_or(1);
        if let Some(v) = extract_top_level_bool(raw, "enabled") {
            cfg.enabled = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "show_system_tray") {
            cfg.show_system_tray = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "tray_use_24h") {
            cfg.tray_use_24h = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "smart_autohide") {
            cfg.smart_autohide = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "magnification") {
            cfg.magnification = v;
        }
        if let Some(v) = extract_top_level_bool(raw, "show_in_screenshots") {
            cfg.show_in_screenshots = v;
        }
        if let Some(v) = extract_top_level_i32(raw, "icon_size_px") {
            cfg.icon_size_px = v.clamp(32, 56) as u32;
        }
        for obj in extract_top_level_array_objects(raw, "pinned_apps") {
            let name = extract_object_string(&obj, "name").unwrap_or_default();
            let target_path = extract_object_string(&obj, "target_path").unwrap_or_default();
            let resolved_exe = extract_object_string(&obj, "resolved_exe")
                .unwrap_or_else(|| normalize_exe_key(&target_path));
            let args = extract_object_string(&obj, "args").unwrap_or_default();
            let icon_path = extract_object_string(&obj, "icon_path")
                .unwrap_or_else(|| target_path.clone());
            let icon_index = extract_object_i32(&obj, "icon_index").unwrap_or(0);
            if !target_path.is_empty() {
                cfg.pinned_apps.push(PinnedDockApp {
                    name: if name.is_empty() {
                        "App".to_string()
                    } else {
                        name
                    },
                    target_path,
                    resolved_exe,
                    args,
                    icon_path,
                    icon_index,
                });
            }
        }
        cfg
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockWindowEntry {
    pub hwnd: isize,
    pub title: String,
    pub is_active: bool,
    pub is_minimized: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningAppGroup {
    pub exe_key: String,
    pub title: String,
    pub exe_path: String,
    pub hwnds: Vec<isize>,
    pub windows: Vec<DockWindowEntry>,
    pub is_active: bool,
    pub aumid: String,
    pub is_pwa: bool,
    pub has_pkg_aumid: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockItemKind {
    Pinned,
    Running,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockItem {
    pub id: String,
    pub label: String,
    pub kind: DockItemKind,
    pub pinned_index: Option<usize>,
    pub target_path: String,
    pub resolved_exe: String,
    pub args: String,
    pub icon_key: String,
    pub icon_path: String,
    pub icon_index: i32,
    pub hwnds: Vec<isize>,
    pub windows: Vec<DockWindowEntry>,
    pub is_focused: bool,
}

pub fn is_browser_exe(stem: &str) -> bool {
    matches!(
        stem.to_ascii_lowercase().as_str(),
        "brave"
            | "chrome"
            | "msedge"
            | "firefox"
            | "opera"
            | "vivaldi"
            | "arc"
            | "zen"
            | "chromium"
    )
}

pub fn extract_pwa_app_id(args: &str, target_path: &str) -> Option<String> {
    let lower_args = args.to_ascii_lowercase();
    if let Some(pos) = lower_args.find("--app-id=") {
        let tail = &lower_args[pos + "--app-id=".len()..];
        let trimmed = tail.trim_start_matches('"');
        let id: String = trimmed
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !id.is_empty() {
            return Some(id);
        }
    }
    for src in [target_path, args] {
        let lower = src.to_ascii_lowercase();
        if let Some(pos) = lower.find("_crx_") {
            let tail = &lower[pos + "_crx_".len()..];
            let id: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if !id.is_empty() {
                return Some(id);
            }
        }
    }
    None
}

pub fn extract_profile_dir_arg(args: &str) -> Option<String> {
    let lower = args.to_ascii_lowercase();
    let flag = "--profile-directory=";
    let pos = lower.find(flag)?;
    let tail = &args[pos + flag.len()..];
    let raw = if let Some(rest) = tail.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        tail.split_whitespace().next().unwrap_or("")
    };
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

pub fn has_regular_browser_title_suffix(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.ends_with(" - brave")
        || lower.ends_with(" - google chrome")
        || lower.ends_with(" - microsoft edge")
        || lower.ends_with(" - opera")
        || lower.ends_with(" - vivaldi")
        || lower.ends_with(" - mozilla firefox")
        || lower.ends_with(" - chromium")
        || lower.ends_with(" — mozilla firefox")
}

pub fn is_pwa_window(aumid: &str, exe_stem: &str, title: &str) -> bool {
    let aumid_lower = aumid.to_ascii_lowercase();
    if aumid_lower.contains("_crx_") {
        return true;
    }
    if is_browser_exe(exe_stem) {
        if aumid.contains('!')
            && !aumid_lower.starts_with("microsoft.microsoftedge")
            && !has_regular_browser_title_suffix(title)
        {
            return true;
        }
        return false;
    }
    false
}

fn aumid_matches_profile(aumid: &str, profile_norm: &str) -> bool {
    if aumid.is_empty() {
        return profile_norm == "default";
    }
    let norm: String = aumid
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if norm.ends_with(profile_norm) {
        return true;
    }
    profile_norm == "default" && !norm.contains("profile")
}

fn push_group_into_slot(
    r: &RunningAppGroup,
    matched_hwnds: &mut Vec<isize>,
    matched_windows: &mut Vec<DockWindowEntry>,
    is_focused: &mut bool,
) {
    matched_hwnds.extend_from_slice(&r.hwnds);
    matched_windows.extend(r.windows.iter().cloned());
    *is_focused |= r.is_active;
}

pub fn merge_pinned_and_running(
    pinned: &[PinnedDockApp],
    running: &[RunningAppGroup],
) -> Vec<DockItem> {
    let mut consumed = vec![false; running.len()];
    let mut matched_hwnds: Vec<Vec<isize>> = vec![Vec::new(); pinned.len()];
    let mut matched_windows: Vec<Vec<DockWindowEntry>> = vec![Vec::new(); pinned.len()];
    let mut pin_focused = vec![false; pinned.len()];

    struct PinMeta {
        exe_key: String,
        stem: String,
        name: String,
        is_shell_apps: bool,
        shell_aumid: Option<String>,
        pwa_id: Option<String>,
        is_pwa_pin: bool,
        profile_dir: Option<String>,
    }

    let metas: Vec<PinMeta> = pinned
        .iter()
        .map(|pin| {
            let target_lower = pin.target_path.to_ascii_lowercase();
            let exe_key = if !pin.resolved_exe.is_empty() {
                pin.resolved_exe.to_ascii_lowercase()
            } else if target_lower.ends_with(".lnk") {
                if file_stem_lower(&pin.icon_path) == "explorer" {
                    normalize_exe_key(&pin.icon_path)
                } else {
                    String::new()
                }
            } else if target_lower.starts_with("shell:appsfolder\\")
                || target_lower.starts_with("ms-settings:")
            {
                String::new()
            } else {
                normalize_exe_key(&pin.target_path)
            };
            let stem = file_stem_lower(&exe_key);
            let name = pin.name.to_ascii_lowercase();
            let args_lower = pin.args.to_ascii_lowercase();
            let is_shell_apps = target_lower.starts_with("shell:appsfolder\\");
            let shell_aumid = target_lower
                .strip_prefix("shell:appsfolder\\")
                .map(|s| s.to_string());
            let pwa_id = extract_pwa_app_id(&pin.args, &pin.target_path);
            let is_pwa_pin =
                pwa_id.is_some() || stem.ends_with("_proxy") || args_lower.contains("--app=");
            let profile_dir = extract_profile_dir_arg(&pin.args);
            PinMeta {
                exe_key,
                stem,
                name,
                is_shell_apps,
                shell_aumid,
                pwa_id,
                is_pwa_pin,
                profile_dir,
            }
        })
        .collect();

    // Pass 1: Specific pins first (installed PWAs + profile-pinned browsers + AppsFolder PWAs)
    for (idx, meta) in metas.iter().enumerate() {
        if !meta.is_pwa_pin && meta.profile_dir.is_none() && !meta.is_shell_apps {
            continue;
        }
        for (r_idx, r) in running.iter().enumerate() {
            if consumed[r_idx] {
                continue;
            }
            let r_stem = file_stem_lower(&r.exe_key);
            let is_match = if meta.is_pwa_pin {
                if !r.is_pwa {
                    false
                } else if let Some(ref pid) = meta.pwa_id {
                    r.aumid.to_ascii_lowercase().contains(pid)
                } else {
                    !has_regular_browser_title_suffix(&r.title)
                        && !meta.name.is_empty()
                        && r.title.to_ascii_lowercase().contains(&meta.name)
                }
            } else if let Some(ref prof) = meta.profile_dir {
                !r.is_pwa
                    && ((!meta.exe_key.is_empty() && r.exe_key == meta.exe_key)
                        || (!meta.stem.is_empty() && meta.stem == r_stem))
                    && aumid_matches_profile(&r.aumid, prof)
            } else if meta.is_shell_apps {
                let exact_aumid = meta
                    .shell_aumid
                    .as_deref()
                    .map(|sa| !sa.is_empty() && r.aumid.eq_ignore_ascii_case(sa))
                    .unwrap_or(false);
                let pwa_title_match = r.is_pwa
                    && !has_regular_browser_title_suffix(&r.title)
                    && !meta.name.is_empty()
                    && r.title.to_ascii_lowercase().contains(&meta.name);
                exact_aumid || pwa_title_match
            } else {
                false
            };

            if is_match {
                consumed[r_idx] = true;
                push_group_into_slot(
                    r,
                    &mut matched_hwnds[idx],
                    &mut matched_windows[idx],
                    &mut pin_focused[idx],
                );
            }
        }
    }

    // Pass 2: General pins (never let regular browser tabs swallow PWA/UWP pins or cross into PWAs)
    for (idx, (pin, meta)) in pinned.iter().zip(metas.iter()).enumerate() {
        if meta.is_pwa_pin || meta.profile_dir.is_some() {
            continue;
        }
        let target_lower = pin.target_path.to_ascii_lowercase();
        for (r_idx, r) in running.iter().enumerate() {
            if consumed[r_idx] || r.is_pwa {
                continue;
            }
            let r_stem = file_stem_lower(&r.exe_key);
            let r_is_browser = is_browser_exe(&r_stem);
            let exact_exe = !meta.exe_key.is_empty() && r.exe_key == meta.exe_key;
            let same_stem = !meta.stem.is_empty()
                && meta.stem == r_stem
                && meta.stem != "applicationframehost";
            let uwp_settings_match = (pin.target_path.eq_ignore_ascii_case("ms-settings:")
                || (meta.is_shell_apps && target_lower.contains("immersivecontrolpanel")))
                && r_stem == "systemsettings";
            let shell_uwp_match = meta.is_shell_apps
                && !r_is_browser
                && ((!meta.name.is_empty() && r.title.to_ascii_lowercase().contains(&meta.name))
                    || (!r_stem.is_empty()
                        && r_stem != "applicationframehost"
                        && target_lower.contains(&r_stem)));
            let uwp_name_match = meta.stem.is_empty()
                && !r_is_browser
                && !meta.name.is_empty()
                && !has_regular_browser_title_suffix(&r.title)
                && r.title.to_ascii_lowercase().contains(&meta.name);

            if exact_exe || same_stem || uwp_settings_match || shell_uwp_match || uwp_name_match {
                consumed[r_idx] = true;
                push_group_into_slot(
                    r,
                    &mut matched_hwnds[idx],
                    &mut matched_windows[idx],
                    &mut pin_focused[idx],
                );
            }
        }
    }

    let mut items = Vec::with_capacity(pinned.len() + running.len());
    for (idx, (pin, meta)) in pinned.iter().zip(metas.into_iter()).enumerate() {
        let mut wins = std::mem::take(&mut matched_windows[idx]);
        wins.sort_by_key(|w| (!w.is_active, w.is_minimized));
        let hwnds: Vec<isize> = if wins.is_empty() {
            std::mem::take(&mut matched_hwnds[idx])
        } else {
            wins.iter().map(|w| w.hwnd).collect()
        };

        let icon_path = if !pin.icon_path.is_empty() {
            pin.icon_path.clone()
        } else {
            pin.target_path.clone()
        };
        let icon_key = format!(
            "pin:{}:{}:{}",
            icon_path.to_ascii_lowercase(),
            pin.icon_index,
            pin.name.to_ascii_lowercase()
        );
        items.push(DockItem {
            id: format!("pin:{}:{}", idx, pin.target_path.to_ascii_lowercase()),
            label: pin.name.clone(),
            kind: DockItemKind::Pinned,
            pinned_index: Some(idx),
            target_path: pin.target_path.clone(),
            resolved_exe: meta.exe_key,
            args: pin.args.clone(),
            icon_key,
            icon_path,
            icon_index: pin.icon_index,
            hwnds,
            windows: wins,
            is_focused: pin_focused[idx],
        });
    }

    // Pass 3: Merge remaining unmatched running groups that belong to the same non-PWA app
    // (e.g. an unpinned multi-profile browser with 2+ windows, or multi-window UWP apps)
    let mut merged_running_indices: Vec<Vec<usize>> = Vec::new();
    let mut group_slot_by_key: HashMap<String, usize> = HashMap::new();
    for (r_idx, r) in running.iter().enumerate() {
        if consumed[r_idx] {
            continue;
        }
        let merge_key = if r.is_pwa && !r.aumid.is_empty() {
            format!("pwa:{}", r.aumid.to_ascii_lowercase())
        } else if !r.exe_key.is_empty() && !r.exe_key.starts_with("uwp:") {
            format!("exe:{}", r.exe_key)
        } else if !r.aumid.is_empty() {
            format!("aumid:{}", r.aumid.to_ascii_lowercase())
        } else {
            format!("idx:{}", r_idx)
        };
        if let Some(&slot) = group_slot_by_key.get(&merge_key) {
            merged_running_indices[slot].push(r_idx);
        } else {
            let slot = merged_running_indices.len();
            group_slot_by_key.insert(merge_key, slot);
            merged_running_indices.push(vec![r_idx]);
        }
    }

    for indices in merged_running_indices {
        let primary = &running[indices[0]];
        let mut wins = Vec::new();
        let mut hwnds = Vec::new();
        let mut is_focused = false;
        let mut best_title = primary.title.clone();
        for &r_idx in &indices {
            let r = &running[r_idx];
            wins.extend(r.windows.iter().cloned());
            hwnds.extend_from_slice(&r.hwnds);
            if r.is_active {
                is_focused = true;
                best_title = r.title.clone();
            }
        }
        wins.sort_by_key(|w| (!w.is_active, w.is_minimized));
        if !wins.is_empty() {
            hwnds = wins.iter().map(|w| w.hwnd).collect();
        }
        let first_hwnd = hwnds.first().copied().unwrap_or(0);
        let is_uwp_or_store = primary.exe_path.is_empty()
            || primary
                .exe_path
                .to_ascii_lowercase()
                .contains("\\windowsapps\\")
            || file_stem_lower(&primary.exe_path) == "applicationframehost"
            || primary.has_pkg_aumid;
        let resolved_icon_path = if (is_uwp_or_store || primary.is_pwa)
            && !primary.aumid.is_empty()
            && (is_uwp_or_store || primary.aumid.contains('!'))
        {
            format!("shell:AppsFolder\\{}", primary.aumid)
        } else {
            primary.exe_path.clone()
        };
        let icon_key = if primary.is_pwa && !primary.aumid.is_empty() {
            format!("run:pwa:{}", primary.aumid.to_ascii_lowercase())
        } else if is_uwp_or_store && !primary.aumid.is_empty() {
            format!("run:appx:{}", primary.aumid.to_ascii_lowercase())
        } else if !primary.exe_key.is_empty() {
            format!("run:{}", primary.exe_key)
        } else {
            format!("hwnd:{}", first_hwnd)
        };
        let label = if primary.is_pwa && !best_title.is_empty() {
            best_title
        } else {
            friendly_name_from_exe(&primary.exe_path, &best_title)
        };
        items.push(DockItem {
            id: if primary.is_pwa && !primary.aumid.is_empty() {
                format!(
                    "run:pwa:{}:{}",
                    primary.aumid.to_ascii_lowercase(),
                    first_hwnd
                )
            } else {
                format!("run:{}:{}", primary.exe_key, first_hwnd)
            },
            label,
            kind: DockItemKind::Running,
            pinned_index: None,
            target_path: if resolved_icon_path.is_empty() {
                primary.exe_path.clone()
            } else {
                resolved_icon_path.clone()
            },
            resolved_exe: primary.exe_key.clone(),
            args: String::new(),
            icon_key,
            icon_path: resolved_icon_path,
            icon_index: 0,
            hwnds,
            windows: wins,
            is_focused,
        });
    }

    items
}

// =========================================================================
// Safe Windows Taskbar Replace / Auto-Hide Management
// =========================================================================

fn find_taskbar_hwnd() -> Option<HWND> {
    let hwnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default() };
    if hwnd == HWND::default() {
        None
    } else {
        Some(hwnd)
    }
}

fn collect_all_taskbar_hwnds() -> Vec<HWND> {
    let mut out = Vec::new();
    if let Some(primary) = find_taskbar_hwnd() {
        out.push(primary);
    }
    let mut prev = HWND::default();
    loop {
        let next = unsafe {
            FindWindowExW(
                HWND::default(),
                prev,
                w!("Shell_SecondaryTrayWnd"),
                PCWSTR::null(),
            )
            .unwrap_or_default()
        };
        if next == HWND::default() {
            break;
        }
        out.push(next);
        prev = next;
    }
    out
}

fn set_all_taskbars_visible(show: bool) {
    let hwnds = collect_all_taskbar_hwnds();
    let cmd = if show { SW_SHOW } else { SW_HIDE };
    for hwnd in hwnds {
        unsafe {
            if show || IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindowAsync(hwnd, cmd);
            }
        }
    }
}

fn find_overflow_hwnd() -> Option<HWND> {
    let xaml =
        unsafe { FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), PCWSTR::null()).unwrap_or_default() };
    if xaml != HWND::default() {
        return Some(xaml);
    }
    let legacy =
        unsafe { FindWindowW(w!("NotifyIconOverflowWindow"), PCWSTR::null()).unwrap_or_default() };
    if legacy != HWND::default() {
        Some(legacy)
    } else {
        None
    }
}

pub fn is_tray_overflow_visible() -> bool {
    find_overflow_hwnd()
        .map(|h| unsafe { IsWindowVisible(h).as_bool() })
        .unwrap_or(false)
}

fn apply_taskbar_ghost_mask(tb: HWND) {
    if !TASKBAR_GHOST_ACTIVE.swap(true, Ordering::SeqCst) {
        let orig = unsafe { GetWindowLongPtrW(tb, GWL_EXSTYLE) };
        TASKBAR_GHOST_ORIG_EXSTYLE.store(orig, Ordering::SeqCst);
        let masked = orig | (WS_EX_LAYERED.0 as isize) | (WS_EX_TRANSPARENT.0 as isize);
        unsafe {
            let _ = SetWindowLongPtrW(tb, GWL_EXSTYLE, masked);
        }
    }
    unsafe {
        let _ = SetLayeredWindowAttributes(tb, COLORREF(0), 0, LWA_ALPHA);
    }
}

fn restore_taskbar_ghost_mask() {
    if TASKBAR_GHOST_ACTIVE.swap(false, Ordering::SeqCst) {
        if let Some(tb) = find_taskbar_hwnd() {
            let orig = TASKBAR_GHOST_ORIG_EXSTYLE.load(Ordering::SeqCst);
            unsafe {
                let _ = SetLayeredWindowAttributes(tb, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowLongPtrW(tb, GWL_EXSTYLE, orig);
                let _ = SetWindowPos(
                    tb,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

fn collect_secondary_taskbar_hwnds() -> Vec<HWND> {
    let mut out = Vec::new();
    let mut prev = HWND::default();
    loop {
        let next = unsafe {
            FindWindowExW(
                HWND::default(),
                prev,
                w!("Shell_SecondaryTrayWnd"),
                PCWSTR::null(),
            )
            .unwrap_or_default()
        };
        if next == HWND::default() {
            break;
        }
        out.push(next);
        prev = next;
    }
    out
}

fn apply_secondary_taskbar_ghost_masks() {
    let hwnds = collect_secondary_taskbar_hwnds();
    if hwnds.is_empty() {
        return;
    }
    if let Ok(mut list) = SECONDARY_GHOST_MASKS.lock() {
        for hwnd in hwnds {
            let raw = hwnd.0 as isize;
            if !list.iter().any(|(h, _)| *h == raw) {
                let orig = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
                list.push((raw, orig));
                let masked = orig | (WS_EX_LAYERED.0 as isize) | (WS_EX_TRANSPARENT.0 as isize);
                unsafe {
                    let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, masked);
                }
            }
            unsafe {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = ShowWindowAsync(hwnd, SW_HIDE);
                }
            }
        }
    }
}

fn restore_secondary_taskbar_ghost_masks() {
    let saved = if let Ok(mut list) = SECONDARY_GHOST_MASKS.lock() {
        std::mem::take(&mut *list)
    } else {
        Vec::new()
    };
    for (raw, orig) in saved {
        let hwnd = HWND(raw as *mut _);
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, orig);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

fn hide_secondary_taskbars() {
    for next in collect_secondary_taskbar_hwnds() {
        unsafe {
            if IsWindowVisible(next).as_bool() {
                let _ = ShowWindowAsync(next, SW_HIDE);
            }
        }
    }
}

pub fn enforce_hidden_taskbar_if_enabled() {
    if TASKBAR_SUPPRESS_HIDE.load(Ordering::Acquire) {
        if TASKBAR_HIDDEN_ACTIVE.load(Ordering::Relaxed) {
            hide_secondary_taskbars();
        }
        return;
    }
    if TASKBAR_HIDDEN_ACTIVE.load(Ordering::Relaxed) {
        set_all_taskbars_visible(false);
    }
}

/// Returns `true` when `fg_hwnd` sits strictly above `overlay_hwnd` in the Z-order (up to 48 steps),
/// such as when an already-maximized app promotes a child/fullscreen surface without changing foreground HWND.
pub fn is_hwnd_behind_foreground(overlay_hwnd: HWND, fg_hwnd: HWND) -> bool {
    if overlay_hwnd == HWND::default()
        || fg_hwnd == HWND::default()
        || fg_hwnd == overlay_hwnd
    {
        return false;
    }
    let mut cur = overlay_hwnd;
    for _ in 0..48 {
        let prev = unsafe { GetWindow(cur, GW_HWNDPREV).unwrap_or_default() };
        if prev == HWND::default() {
            break;
        }
        if prev == fg_hwnd {
            return true;
        }
        cur = prev;
    }
    false
}

pub fn set_windows_taskbar_autohide(enable_replace: bool) {
    let Ok(_guard) = TASKBAR_HIDE_MUTEX.lock() else {
        return;
    };
    if enable_replace {
        let Some(hwnd) = find_taskbar_hwnd() else {
            return;
        };
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        let cur_state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) } as u32;
        let was_autohide = (cur_state & ABS_AUTOHIDE) != 0;
        if !TASKBAR_STATE_MODIFIED.load(Ordering::SeqCst) {
            ORIGINAL_TASKBAR_AUTOHIDE.store(was_autohide, Ordering::SeqCst);
            TASKBAR_STATE_MODIFIED.store(true, Ordering::SeqCst);
        }
        if !was_autohide {
            abd.lParam = LPARAM(ABS_AUTOHIDE as isize);
            unsafe {
                let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
            }
        }
        TASKBAR_HIDDEN_ACTIVE.store(true, Ordering::SeqCst);
        ensure_taskbar_watchdog_spawned(ORIGINAL_TASKBAR_AUTOHIDE.load(Ordering::SeqCst));
        set_all_taskbars_visible(false);
        // Explorer asynchronously re-shows secondary taskbars after ABM_SETSTATE; catch bounces cleanly
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(180));
            enforce_hidden_taskbar_if_enabled();
            std::thread::sleep(std::time::Duration::from_millis(420));
            enforce_hidden_taskbar_if_enabled();
        });
    } else {
        drop(_guard);
        restore_windows_taskbar_if_modified();
    }
}

/// Offloads SHAppBarMessage taskbar hiding/restoring off the UI thread so a busy
/// Explorer shell at Windows boot never freezes the Island/Dock message pump.
pub fn set_windows_taskbar_autohide_async(enable_replace: bool) {
    TASKBAR_DESIRED_AUTOHIDE.store(enable_replace, Ordering::SeqCst);
    if TASKBAR_ASYNC_PENDING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    std::thread::spawn(|| loop {
        let mut desired = TASKBAR_DESIRED_AUTOHIDE.load(Ordering::SeqCst);
        if desired {
            // If instant logon launched us before Explorer finished creating Shell_TrayWnd,
            // wait briefly in 250ms steps off the UI thread so taskbar hiding still applies cleanly.
            for _ in 0..36 {
                if !TASKBAR_DESIRED_AUTOHIDE.load(Ordering::SeqCst) {
                    desired = false;
                    break;
                }
                if find_taskbar_hwnd().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
        set_windows_taskbar_autohide(desired);
        TASKBAR_ASYNC_PENDING.store(false, Ordering::Release);
        if TASKBAR_DESIRED_AUTOHIDE.load(Ordering::SeqCst) == desired {
            break;
        }
        if TASKBAR_ASYNC_PENDING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            break;
        }
    });
}

pub(crate) fn parse_watchdog_args_from<I, S>(args: I) -> Option<(u32, bool)>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut it = args.into_iter();
    let flag = it.next()?;
    if flag.as_ref() != "--taskbar-watchdog" {
        return None;
    }
    let pid: u32 = it.next()?.as_ref().parse().ok()?;
    let orig = match it.next()?.as_ref() {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    Some((pid, orig))
}

pub fn parse_watchdog_args() -> Option<(u32, bool)> {
    parse_watchdog_args_from(std::env::args().skip(1))
}

fn watchdog_stop_event_name(pid: u32) -> Vec<u16> {
    to_wide_null(&format!("Local\\NotDynamicIslandTaskbarWatchdogStop_{}", pid))
}

fn ensure_taskbar_watchdog_spawned(orig_autohide: bool) {
    if WATCHDOG_STOP_EVENT.load(Ordering::Acquire) != 0 {
        return;
    }
    let cur_pid = std::process::id();
    let ev_name = watchdog_stop_event_name(cur_pid);
    let Ok(ev_handle) = (unsafe { CreateEventW(None, true, false, PCWSTR(ev_name.as_ptr())) }) else {
        return;
    };
    if ev_handle.is_invalid() {
        return;
    }
    if WATCHDOG_STOP_EVENT
        .compare_exchange(0, ev_handle.0 as isize, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        unsafe {
            let _ = CloseHandle(ev_handle);
        }
        return;
    }

    let Ok(exe) = std::env::current_exe() else {
        stop_taskbar_watchdog();
        return;
    };
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let spawn_res = std::process::Command::new(exe)
        .arg("--taskbar-watchdog")
        .arg(cur_pid.to_string())
        .arg(if orig_autohide { "1" } else { "0" })
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn();
    if spawn_res.is_err() {
        stop_taskbar_watchdog();
    }
}

fn stop_taskbar_watchdog() {
    let raw = WATCHDOG_STOP_EVENT.swap(0, Ordering::AcqRel);
    if raw != 0 {
        let h = HANDLE(raw as *mut _);
        unsafe {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
        }
    }
}

fn force_restore_windows_taskbar(orig_autohide: bool) {
    let ghost_bits = (WS_EX_LAYERED.0 as isize) | (WS_EX_TRANSPARENT.0 as isize);
    for hwnd in collect_all_taskbar_hwnds() {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if (ex & ghost_bits) == ghost_bits {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !ghost_bits);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
    set_all_taskbars_visible(true);
    if let Some(tb) = find_taskbar_hwnd() {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: tb,
            lParam: LPARAM(if orig_autohide { ABS_AUTOHIDE as isize } else { 0 }),
            ..Default::default()
        };
        unsafe {
            let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(120));
    set_all_taskbars_visible(true);
}

pub fn run_taskbar_watchdog(parent_pid: u32, orig_autohide: bool) {
    crate::system::eco_qos::enable_watchdog_efficiency_mode();
    // Signal User32 input-idle immediately so spawning this GUI-subsystem watchdog
    // never triggers Windows's 5-7s IDC_APPSTARTING loading cursor.
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
    }
    let Ok(h_parent) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) }) else {
        force_restore_windows_taskbar(orig_autohide);
        return;
    };
    let ev_name = watchdog_stop_event_name(parent_pid);
    let h_stop_opt =
        unsafe { CreateEventW(None, true, false, PCWSTR(ev_name.as_ptr())) }.ok();
    let parent_exited = match h_stop_opt {
        Some(h_stop) if !h_stop.is_invalid() => {
            let wait_res = unsafe { WaitForMultipleObjects(&[h_stop, h_parent], false, INFINITE) };
            unsafe {
                let _ = CloseHandle(h_stop);
            }
            wait_res.0 == WAIT_OBJECT_0.0 + 1
        }
        _ => {
            let wait_res = unsafe { WaitForSingleObject(h_parent, INFINITE) };
            wait_res == WAIT_OBJECT_0
        }
    };
    unsafe {
        let _ = CloseHandle(h_parent);
    }
    if parent_exited {
        force_restore_windows_taskbar(orig_autohide);
    }
}

pub fn restore_windows_taskbar_if_modified() {
    stop_taskbar_watchdog();
    TASKBAR_SUPPRESS_HIDE.store(false, Ordering::SeqCst);
    restore_taskbar_ghost_mask();
    restore_secondary_taskbar_ghost_masks();
    let Ok(_guard) = TASKBAR_HIDE_MUTEX.lock() else {
        return;
    };
    let was_hidden = TASKBAR_HIDDEN_ACTIVE.swap(false, Ordering::SeqCst);
    let was_modified = TASKBAR_STATE_MODIFIED.swap(false, Ordering::SeqCst);
    if was_hidden || was_modified {
        set_all_taskbars_visible(true);
    }
    if was_modified {
        if let Some(hwnd) = find_taskbar_hwnd() {
            let restore_flag = if ORIGINAL_TASKBAR_AUTOHIDE.load(Ordering::SeqCst) {
                ABS_AUTOHIDE as isize
            } else {
                0
            };
            let mut abd = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                lParam: LPARAM(restore_flag),
                ..Default::default()
            };
            unsafe {
                let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
            }
        }
    }
}

// =========================================================================
// Accurate Taskbar Pin Auto-Import (Taskband Favorites PIDLs + .lnk fallback)
// =========================================================================

struct ComApartmentGuard(bool);

impl ComApartmentGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.0 >= 0)
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn is_self_pinned_target(name: &str, target_path: &str, resolved_exe: &str) -> bool {
    let self_stem = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_else(|| "not_dynamic_island".to_string());
    let check = |s: &str| {
        let lower = s.to_ascii_lowercase();
        lower.contains("not_dynamic_island") || (!self_stem.is_empty() && file_stem_lower(&lower) == self_stem)
    };
    check(name) || check(target_path) || check(resolved_exe)
}

/// Parses Windows Explorer `Taskband\Favorites` binary PIDL stream `[tag:u8][len:u32 LE][pidl]...[0xFF]`.
pub fn parse_taskband_favorites_pidls(blob: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < blob.len() {
        let tag = blob[pos];
        if tag == 0xFF {
            break;
        }
        if pos + 5 > blob.len() {
            break;
        }
        let len =
            u32::from_le_bytes([blob[pos + 1], blob[pos + 2], blob[pos + 3], blob[pos + 4]])
                as usize;
        let start = pos + 5;
        let end = start.saturating_add(len);
        if end > blob.len() {
            break;
        }
        if tag == 0x00 && len >= 4 {
            out.push(&blob[start..end]);
        }
        pos = end;
    }
    out
}

fn read_taskband_favorites_blob() -> Option<Vec<u8>> {
    let subkey = to_wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband");
    let val_name = to_wide_null("Favorites");
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey) }
        .is_err()
    {
        return None;
    }

    let mut byte_len = 0u32;
    let q_size = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            None,
            Some(&mut byte_len),
        )
    };
    if q_size.is_err() || byte_len == 0 || byte_len > 262_144 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf = vec![0u8; byte_len as usize];
    let q_data = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q_data.is_ok() {
        buf.truncate(byte_len as usize);
        Some(buf)
    } else {
        None
    }
}

unsafe fn take_cotask_pwstr(pw: PWSTR) -> String {
    if pw.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    unsafe {
        while *pw.0.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(pw.0, len));
        CoTaskMemFree(Some(pw.0 as *const _));
        sanitize_single_line(&s)
    }
}

fn normalize_apps_folder_target(raw_parsing: &str) -> String {
    let clean = sanitize_single_line(raw_parsing);
    let lower = clean.to_ascii_lowercase();
    const APPS_GUID_PREFIX: &str = "::{4234d49b-0245-4df3-b780-3893943456e1}\\";
    if lower.starts_with("shell:appsfolder\\") {
        clean
    } else if lower.starts_with(APPS_GUID_PREFIX) {
        format!("shell:AppsFolder\\{}", &clean[APPS_GUID_PREFIX.len()..])
    } else if clean.contains('!') {
        format!("shell:AppsFolder\\{}", clean)
    } else {
        clean
    }
}

fn infer_uwp_exe_hint(name: &str, parsing_target: &str) -> String {
    let hay = format!("{} {}", name, parsing_target).to_ascii_lowercase();
    if hay.contains("windowsterminal") || hay == "terminal " || hay.starts_with("terminal ") {
        "windowsterminal.exe".to_string()
    } else if hay.contains("spotify") {
        "spotify.exe".to_string()
    } else if hay.contains("whatsapp") {
        "whatsapp.exe".to_string()
    } else if hay.contains("immersivecontrolpanel") || hay.contains("windows.settings") {
        "systemsettings.exe".to_string()
    } else if hay.contains("msedge") {
        "msedge.exe".to_string()
    } else if hay.contains("windowscalculator") {
        "calculatorapp.exe".to_string()
    } else {
        String::new()
    }
}

fn import_from_taskband_favorites() -> Vec<PinnedDockApp> {
    let mut pins = Vec::new();
    let Some(blob) = read_taskband_favorites_blob() else {
        return pins;
    };
    let pidls = parse_taskband_favorites_pidls(&blob);
    for pidl_bytes in pidls {
        // Ensure zero terminator safety
        let mut aligned = Vec::with_capacity(pidl_bytes.len() + 2);
        aligned.extend_from_slice(pidl_bytes);
        aligned.extend_from_slice(&[0u8, 0u8]);
        let Some(item) = (unsafe { create_shell_item_from_pidl(&aligned) }) else {
            continue;
        };

        let display_name = unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY).ok() }
            .map(|pw| unsafe { take_cotask_pwstr(pw) })
            .unwrap_or_default();

        let fs_path = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).ok() }
            .map(|pw| unsafe { take_cotask_pwstr(pw) })
            .unwrap_or_default();

        let resolved = if !fs_path.is_empty() {
            let p = PathBuf::from(&fs_path);
            if p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("lnk"))
                .unwrap_or(false)
            {
                resolve_lnk_to_pinned(&p).map(|mut app| {
                    if !display_name.is_empty() {
                        app.name = display_name.clone();
                    }
                    app
                })
            } else if p.exists() {
                let name = if !display_name.is_empty() {
                    display_name.clone()
                } else {
                    p.file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_string()
                };
                Some(PinnedDockApp {
                    name,
                    target_path: fs_path.clone(),
                    resolved_exe: normalize_exe_key(&fs_path),
                    args: String::new(),
                    icon_path: fs_path,
                    icon_index: 0,
                })
            } else {
                None
            }
        } else {
            let parsing = unsafe { item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok() }
                .map(|pw| unsafe { take_cotask_pwstr(pw) })
                .unwrap_or_default();
            let target = normalize_apps_folder_target(&parsing);
            if target.is_empty() {
                None
            } else {
                let name = if !display_name.is_empty() {
                    display_name.clone()
                } else {
                    "App".to_string()
                };
                let hint = infer_uwp_exe_hint(&name, &target);
                Some(PinnedDockApp {
                    name,
                    target_path: target.clone(),
                    resolved_exe: hint,
                    args: String::new(),
                    icon_path: target,
                    icon_index: 0,
                })
            }
        };

        if let Some(app) = resolved {
            if is_self_pinned_target(&app.name, &app.target_path, &app.resolved_exe) {
                continue;
            }
            if !pins.iter().any(|p: &PinnedDockApp| {
                p.target_path.eq_ignore_ascii_case(&app.target_path)
                    && p.args.eq_ignore_ascii_case(&app.args)
            }) {
                pins.push(app);
            }
        }
    }
    pins
}

pub fn import_windows_taskbar_pins() -> Vec<PinnedDockApp> {
    let _com = ComApartmentGuard::enter();
    let mut pins = import_from_taskband_favorites();

    if pins.is_empty() {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let taskbar_dir = PathBuf::from(appdata)
                .join("Microsoft")
                .join("Internet Explorer")
                .join("Quick Launch")
                .join("User Pinned")
                .join("TaskBar");

            if let Ok(entries) = fs::read_dir(&taskbar_dir) {
                let mut lnk_paths: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok().map(|de| de.path()))
                    .filter(|p| {
                        p.is_file()
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("lnk"))
                                .unwrap_or(false)
                    })
                    .collect();
                lnk_paths.sort_by_key(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.to_ascii_lowercase())
                        .unwrap_or_default()
                });

                for lnk in lnk_paths {
                    if let Some(app) = resolve_lnk_to_pinned(&lnk) {
                        if is_self_pinned_target(&app.name, &app.target_path, &app.resolved_exe) {
                            continue;
                        }
                        if !pins.iter().any(|p: &PinnedDockApp| {
                            p.target_path.eq_ignore_ascii_case(&app.target_path)
                                && p.args.eq_ignore_ascii_case(&app.args)
                        }) {
                            pins.push(app);
                        }
                    }
                }
            }
        }
    }

    if pins.is_empty() {
        pins = build_portable_fallback_pins();
    }
    pins
}

fn build_portable_fallback_pins() -> Vec<PinnedDockApp> {
    let mut out = Vec::new();
    let sys_root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("windir"))
        .unwrap_or_default();

    if !sys_root.is_empty() {
        let explorer = PathBuf::from(&sys_root).join("explorer.exe");
        if explorer.exists() {
            let p = explorer.to_string_lossy().to_string();
            out.push(PinnedDockApp {
                name: "File Explorer".to_string(),
                resolved_exe: normalize_exe_key(&p),
                target_path: p.clone(),
                args: String::new(),
                icon_path: p,
                icon_index: 0,
            });
        }
    }

    for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(pf) = std::env::var(env_key) {
            let edge = PathBuf::from(pf)
                .join("Microsoft")
                .join("Edge")
                .join("Application")
                .join("msedge.exe");
            if edge.exists() {
                let p = edge.to_string_lossy().to_string();
                out.push(PinnedDockApp {
                    name: "Microsoft Edge".to_string(),
                    resolved_exe: normalize_exe_key(&p),
                    target_path: p.clone(),
                    args: String::new(),
                    icon_path: p,
                    icon_index: 0,
                });
                break;
            }
        }
    }

    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let wt = PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join("wt.exe");
        if wt.exists() {
            let p = wt.to_string_lossy().to_string();
            out.push(PinnedDockApp {
                name: "Terminal".to_string(),
                resolved_exe: normalize_exe_key(&p),
                target_path: p.clone(),
                args: String::new(),
                icon_path: p,
                icon_index: 0,
            });
        }
    }

    if !sys_root.is_empty() {
        let notepad = PathBuf::from(&sys_root).join("System32").join("notepad.exe");
        if notepad.exists() {
            let p = notepad.to_string_lossy().to_string();
            out.push(PinnedDockApp {
                name: "Notepad".to_string(),
                resolved_exe: normalize_exe_key(&p),
                target_path: p.clone(),
                args: String::new(),
                icon_path: p,
                icon_index: 0,
            });
        }
    }

    out.push(PinnedDockApp {
        name: "Settings".to_string(),
        target_path: "ms-settings:".to_string(),
        resolved_exe: "systemsettings.exe".to_string(),
        args: String::new(),
        icon_path: String::new(),
        icon_index: 0,
    });
    out
}

fn resolve_lnk_to_pinned(lnk_path: &Path) -> Option<PinnedDockApp> {
    let lnk_str = sanitize_single_line(&lnk_path.to_string_lossy());
    if lnk_str.is_empty() || !lnk_path.exists() {
        return None;
    }
    let name = lnk_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_single_line)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "App".to_string());

    let mut target = String::new();
    let mut args = String::new();
    let mut icon_path = String::new();
    let mut icon_index = 0i32;
    let mut lnk_aumid = String::new();

    unsafe {
        if let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
        {
            if let Ok(pf) = link.cast::<IPersistFile>() {
                let wide = to_wide_null(&lnk_str);
                if pf.Load(PCWSTR(wide.as_ptr()), STGM_READ).is_ok() {
                    let mut buf = vec![0u16; 520];
                    if link.GetPath(&mut buf, null_mut(), 0).is_ok() {
                        target = expand_env_vars(&from_wide_null(&buf));
                    }
                    let mut abuf = vec![0u16; 520];
                    if link.GetArguments(&mut abuf).is_ok() {
                        args = sanitize_single_line(&from_wide_null(&abuf));
                    }
                    let mut ibuf = vec![0u16; 520];
                    let mut iidx = 0i32;
                    if link.GetIconLocation(&mut ibuf, &mut iidx).is_ok() {
                        let raw_icon = expand_env_vars(&from_wide_null(&ibuf));
                        if !raw_icon.is_empty() && Path::new(&raw_icon).exists() {
                            icon_path = raw_icon;
                            icon_index = iidx;
                        }
                    }
                    if target.is_empty() {
                        if let Ok(ps) = link.cast::<IPropertyStore>() {
                            if let Ok(val) = ps.GetValue(&PKEY_APP_USER_MODEL_ID) {
                                let raw_aumid = sanitize_single_line(&val.to_string());
                                if raw_aumid.contains('!') {
                                    lnk_aumid = raw_aumid;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut resolved_exe = if !target.is_empty() && Path::new(&target).exists() {
        normalize_exe_key(&target)
    } else {
        String::new()
    };

    let (final_target, final_icon) = if !resolved_exe.is_empty() {
        let icon = if !icon_path.is_empty() {
            icon_path
        } else {
            target.clone()
        };
        (target, icon)
    } else if !lnk_aumid.is_empty() {
        let normalized = normalize_apps_folder_target(&lnk_aumid);
        resolved_exe = infer_uwp_exe_hint(&name, &normalized);
        let icon = if !icon_path.is_empty() {
            icon_path
        } else {
            normalized.clone()
        };
        (normalized, icon)
    } else {
        if file_stem_lower(&icon_path) == "explorer" {
            resolved_exe = normalize_exe_key(&icon_path);
        }
        let icon = if !icon_path.is_empty() {
            icon_path
        } else {
            lnk_str.clone()
        };
        (lnk_str, icon)
    };

    Some(PinnedDockApp {
        name,
        target_path: final_target,
        resolved_exe,
        args,
        icon_path: final_icon,
        icon_index,
    })
}

// =========================================================================
// Single-Pass Window Enumeration + Obstruction Detection
// =========================================================================

struct DockScanEntry {
    group_key: String,
    exe_key: String,
    exe_path: String,
    title: String,
    hwnd: isize,
    is_active: bool,
    is_minimized: bool,
    aumid: String,
    is_pwa: bool,
    has_pkg_aumid: bool,
}

struct DockScanState {
    exclude_hwnds: Vec<isize>,
    fg_hwnd: isize,
    mon_rect: RECT,
    trigger_y: i32,
    check_obstruction: bool,
    obstructed: bool,
    entries: Vec<DockScanEntry>,
}

fn query_window_aumid(hwnd: HWND) -> String {
    unsafe {
        let mut ppv: *mut core::ffi::c_void = null_mut();
        let hr = SHGetPropertyStoreForWindow(hwnd, &IPropertyStore::IID, &mut ppv);
        if hr.is_err() || ppv.is_null() {
            return String::new();
        }
        let store: IPropertyStore = IPropertyStore::from_raw(ppv);
        let Ok(val) = store.GetValue(&PKEY_APP_USER_MODEL_ID) else {
            return String::new();
        };
        sanitize_single_line(&val.to_string())
    }
}

unsafe extern "system" fn find_core_window_pid_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let out_pid = unsafe { &mut *(lparam.0 as *mut u32) };
    let mut cls = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut cls) };
    if len > 0 {
        let name = String::from_utf16_lossy(&cls[..len as usize]);
        if name == "Windows.UI.Core.CoreWindow" {
            let mut pid = 0u32;
            unsafe {
                let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
            }
            if pid != 0 {
                *out_pid = pid;
                return BOOL(0);
            }
        }
    }
    BOOL(1)
}

pub(crate) fn is_window_obstructing_dock(
    rect: RECT,
    mon: RECT,
    trigger_y: i32,
    is_maximized: bool,
) -> bool {
    let mon_w = (mon.right - mon.left).max(1);
    let overlap_x = (rect.right.min(mon.right) - rect.left.max(mon.left)).max(0);
    let same_monitor = overlap_x > mon_w / 2 && rect.top < mon.bottom && rect.bottom > mon.top;
    if !same_monitor {
        return false;
    }
    let covers_width = overlap_x as f32 >= mon_w as f32 * 0.85;
    let covers_bottom = rect.bottom >= trigger_y;
    let is_fullscreen = rect.left <= mon.left + 4
        && rect.top <= mon.top + 4
        && rect.right >= mon.right - 4
        && rect.bottom >= mon.bottom - 4;
    (is_maximized || is_fullscreen || covers_width) && covers_bottom
}

unsafe extern "system" fn enum_dock_scan_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = unsafe { &mut *(lparam.0 as *mut DockScanState) };
    let raw_hwnd = hwnd.0 as isize;
    if state.exclude_hwnds.contains(&raw_hwnd) {
        return BOOL(1);
    }
    if !unsafe { IsWindowVisible(hwnd).as_bool() } {
        return BOOL(1);
    }

    // Ignore cloaked (hidden virtual desktop / suspended UWP) windows
    let mut cloaked = 0u32;
    if unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            size_of::<u32>() as u32,
        )
        .is_ok()
    } && cloaked != 0
    {
        return BOOL(1);
    }

    let mut cls_buf = [0u16; 96];
    let cls_len = unsafe { GetClassNameW(hwnd, &mut cls_buf) };
    let cls_name = if cls_len > 0 {
        String::from_utf16_lossy(&cls_buf[..cls_len as usize])
    } else {
        String::new()
    };
    if matches!(
        cls_name.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "TopLevelWindowForOverflowXamlIsland"
            | "NotifyIconOverflowWindow"
            | "Windows.UI.Core.CoreWindow"
            | "NotDynamicIsland_Class"
            | "NotDynamicIsland_Dock_Class"
            | "NotDynamicIsland_Tray_Class"
            | "NotDynamicIsland_GlassMenu_Class"
            | "NotDynamicIsland_DockSwitcher_Class"
    ) {
        return BOOL(1);
    }

    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let is_appwindow = (ex_style & WS_EX_APPWINDOW.0) != 0;
    let is_toolwindow = (ex_style & WS_EX_TOOLWINDOW.0) != 0;

    let mut rect = RECT::default();
    let got_rect = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut _ as *mut _,
            size_of::<RECT>() as u32,
        )
        .is_ok()
            || GetWindowRect(hwnd, &mut rect).is_ok()
    };
    if !got_rect {
        return BOOL(1);
    }

    // Bottom obstruction check (reuses same EnumWindows pass, including foreground fullscreen toolwindows)
    if state.check_obstruction
        && !state.obstructed
        && (!is_toolwindow || is_appwindow || raw_hwnd == state.fg_hwnd)
        && !unsafe { IsIconic(hwnd).as_bool() }
    {
        let is_maximized = unsafe { IsZoomed(hwnd).as_bool() };
        if is_window_obstructing_dock(rect, state.mon_rect, state.trigger_y, is_maximized) {
            state.obstructed = true;
        }
    }

    if is_toolwindow && !is_appwindow {
        return BOOL(1);
    }

    // Taskbar eligibility checks for open running app items
    let owner = unsafe { GetWindow(hwnd, GW_OWNER).unwrap_or_default() };
    if owner != HWND::default() && !is_appwindow {
        return BOOL(1);
    }
    if (rect.right - rect.left) <= 1 || (rect.bottom - rect.top) <= 1 {
        return BOOL(1);
    }

    let mut title_buf = [0u16; 256];
    let title_len = unsafe { GetWindowTextW(hwnd, &mut title_buf) };
    if title_len <= 0 {
        return BOOL(1);
    }
    let title = sanitize_single_line(&String::from_utf16_lossy(&title_buf[..title_len as usize]));
    if title.is_empty() {
        return BOOL(1);
    }

    let is_appframe = cls_name == "ApplicationFrameWindow";
    let frame_aumid = if is_appframe {
        query_window_aumid(hwnd)
    } else {
        String::new()
    };

    let mut pid = 0u32;
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if is_appframe {
        let mut child_pid = 0u32;
        unsafe {
            let _ = EnumChildWindows(
                hwnd,
                Some(find_core_window_pid_proc),
                LPARAM(&mut child_pid as *mut _ as isize),
            );
        }
        if child_pid != 0 {
            pid = child_pid;
        }
    }

    let (exe_path_opt, proc_aumid) = if pid != 0 {
        query_process_identity(pid)
    } else {
        (None, String::new())
    };
    let exe_path = exe_path_opt.unwrap_or_default();
    let has_pkg_aumid = !proc_aumid.is_empty();

    let stem = file_stem_lower(&exe_path);
    let aumid = if !frame_aumid.is_empty() {
        frame_aumid
    } else if is_browser_exe(&stem) || stem == "applicationframehost" || exe_path.is_empty() {
        let win_aumid = query_window_aumid(hwnd);
        if win_aumid.is_empty() {
            proc_aumid
        } else {
            win_aumid
        }
    } else {
        proc_aumid
    };
    let exe_key = if !exe_path.is_empty() && stem != "applicationframehost" {
        normalize_exe_key(&exe_path)
    } else if !aumid.is_empty() {
        format!("uwp:{}", aumid.to_ascii_lowercase())
    } else {
        format!("uwp:{}", title.to_ascii_lowercase())
    };
    let is_pwa = is_pwa_window(&aumid, &stem, &title);
    let group_key = if is_pwa && !aumid.is_empty() {
        format!("pwa:{}", aumid.to_ascii_lowercase())
    } else if is_browser_exe(&stem) && !aumid.is_empty() {
        format!("browser:{}:{}", exe_key, aumid.to_ascii_lowercase())
    } else {
        exe_key.clone()
    };

    let is_active = raw_hwnd == state.fg_hwnd;
    let is_minimized = unsafe { IsIconic(hwnd).as_bool() };
    state.entries.push(DockScanEntry {
        group_key,
        exe_key,
        exe_path,
        title,
        hwnd: raw_hwnd,
        is_active,
        is_minimized,
        aumid,
        is_pwa,
        has_pkg_aumid,
    });
    BOOL(1)
}

pub fn scan_dock_state(
    config: &DockConfig,
    mon_rect: RECT,
    trigger_y: i32,
    check_obstruction: bool,
    exclude_hwnds: &[isize],
) -> (Vec<DockItem>, bool) {
    let fg_hwnd = unsafe { GetForegroundWindow().0 as isize };
    let mut state = DockScanState {
        exclude_hwnds: exclude_hwnds.to_vec(),
        fg_hwnd,
        mon_rect,
        trigger_y,
        check_obstruction,
        obstructed: false,
        entries: Vec::new(),
    };

    unsafe {
        let _ = EnumWindows(
            Some(enum_dock_scan_proc),
            LPARAM(&mut state as *mut _ as isize),
        );
    }

    let mut groups: Vec<RunningAppGroup> = Vec::new();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    for ent in state.entries {
        let win_entry = DockWindowEntry {
            hwnd: ent.hwnd,
            title: ent.title.clone(),
            is_active: ent.is_active,
            is_minimized: ent.is_minimized,
        };
        if let Some(&idx) = index_by_key.get(&ent.group_key) {
            let g = &mut groups[idx];
            g.hwnds.push(ent.hwnd);
            g.windows.push(win_entry);
            g.is_active |= ent.is_active;
            if ent.is_active {
                g.title = ent.title;
            }
        } else {
            let idx = groups.len();
            index_by_key.insert(ent.group_key, idx);
            groups.push(RunningAppGroup {
                exe_key: ent.exe_key,
                title: ent.title,
                exe_path: ent.exe_path,
                hwnds: vec![ent.hwnd],
                windows: vec![win_entry],
                is_active: ent.is_active,
                aumid: ent.aumid,
                is_pwa: ent.is_pwa,
                has_pkg_aumid: ent.has_pkg_aumid,
            });
        }
    }

    let items = merge_pinned_and_running(&config.pinned_apps, &groups);
    (items, state.obstructed)
}

// =========================================================================
// Lock-Free App Launch, Focus, Minimized/Elevated Restore & Start / Win+X
// =========================================================================

pub fn spawn_activate_or_launch_dock_item(item: DockItem) {
    std::thread::spawn(move || {
        if item.hwnds.is_empty() {
            shell_open_target(&item.target_path, &item.args, "open");
            return;
        }
        let target_raw = if item.is_focused && item.hwnds.len() > 1 {
            item.hwnds[1]
        } else {
            item.hwnds[0]
        };
        let hwnd = HWND(target_raw as *mut _);
        let was_iconic = unsafe { IsIconic(hwnd).as_bool() };
        unsafe {
            if item.is_focused && item.hwnds.len() == 1 && !was_iconic {
                let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
                return;
            }
            if was_iconic {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
            SwitchToThisWindow(hwnd, true);
            let _ = SetForegroundWindow(hwnd);
            let _ = BringWindowToTop(hwnd);
        }
        if was_iconic {
            std::thread::sleep(std::time::Duration::from_millis(45));
            if unsafe { IsIconic(hwnd).as_bool() } {
                // UIPI blocks non-elevated ShowWindow/SwitchToThisWindow on elevated windows (e.g. Task Manager).
                // Invoke the target via ShellExecuteW so its single-instance activator restores/focuses itself.
                if !item.target_path.is_empty() {
                    shell_open_target(&item.target_path, &item.args, "open");
                } else if !item.resolved_exe.is_empty() {
                    shell_open_target(&item.resolved_exe, "", "open");
                }
            }
        }
    });
}

pub fn spawn_new_dock_instance(target_path: String, args: String) {
    std::thread::spawn(move || {
        shell_open_target(&target_path, &args, "open");
    });
}

pub fn spawn_activate_specific_window(
    hwnd_raw: isize,
    target_path: String,
    args: String,
    resolved_exe: String,
) {
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd_raw as *mut _);
        let was_iconic = unsafe { IsIconic(hwnd).as_bool() };
        unsafe {
            if was_iconic {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
            SwitchToThisWindow(hwnd, true);
            let _ = SetForegroundWindow(hwnd);
            let _ = BringWindowToTop(hwnd);
        }
        if was_iconic {
            std::thread::sleep(std::time::Duration::from_millis(45));
            if unsafe { IsIconic(hwnd).as_bool() } {
                if !target_path.is_empty() {
                    shell_open_target(&target_path, &args, "open");
                } else if !resolved_exe.is_empty() {
                    shell_open_target(&resolved_exe, "", "open");
                }
            }
        }
    });
}

pub fn spawn_close_specific_window(hwnd_raw: isize) {
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    });
}

pub fn spawn_close_dock_windows(hwnds: Vec<isize>) {
    std::thread::spawn(move || {
        for raw in hwnds {
            let hwnd = HWND(raw as *mut _);
            unsafe {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    });
}

fn send_key_combo(keys: &[VIRTUAL_KEY]) -> u32 {
    if keys.is_empty() {
        return 0;
    }
    let mut inputs = Vec::with_capacity(keys.len() * 2);
    for &vk in keys {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    ..Default::default()
                },
            },
        });
    }
    for &vk in keys.iter().rev() {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        });
    }
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) }
}

pub fn spawn_open_start_menu() {
    std::thread::spawn(|| {
        if send_key_combo(&[VK_LWIN]) == 0 {
            if let Some(tb) = find_taskbar_hwnd() {
                unsafe {
                    let _ = PostMessageW(tb, WM_SYSCOMMAND, WPARAM(SC_TASKLIST as usize), LPARAM(0));
                }
            }
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinXAction {
    InstalledApps,
    MobilityCenter,
    PowerOptions,
    EventViewer,
    System,
    DeviceManager,
    NetworkConnections,
    DiskManagement,
    ComputerManagement,
    Terminal,
    TerminalAdmin,
    TaskManager,
    Settings,
    FileExplorer,
    Search,
    Run,
    SignOut,
    Sleep,
    Shutdown,
    Restart,
    Desktop,
}

fn system32_tool(tool: &str) -> String {
    let sys_root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("windir"))
        .unwrap_or_default();
    if sys_root.is_empty() {
        tool.to_string()
    } else {
        PathBuf::from(sys_root)
            .join("System32")
            .join(tool)
            .to_string_lossy()
            .to_string()
    }
}

fn resolve_terminal_exe() -> String {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let wt = PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join("wt.exe");
        if wt.exists() {
            return wt.to_string_lossy().to_string();
        }
    }
    system32_tool("WindowsPowerShell\\v1.0\\powershell.exe")
}

pub fn spawn_winx_action(action: WinXAction) {
    std::thread::spawn(move || match action {
        WinXAction::InstalledApps => shell_open_target("ms-settings:appsfeatures", "", "open"),
        WinXAction::MobilityCenter => shell_open_target(&system32_tool("mblctr.exe"), "", "open"),
        WinXAction::PowerOptions => shell_open_target("ms-settings:powersleep", "", "open"),
        WinXAction::EventViewer => shell_open_target(&system32_tool("eventvwr.msc"), "", "open"),
        WinXAction::System => shell_open_target("ms-settings:about", "", "open"),
        WinXAction::DeviceManager => shell_open_target(&system32_tool("devmgmt.msc"), "", "open"),
        WinXAction::NetworkConnections => shell_open_target(&system32_tool("ncpa.cpl"), "", "open"),
        WinXAction::DiskManagement => shell_open_target(&system32_tool("diskmgmt.msc"), "", "open"),
        WinXAction::ComputerManagement => {
            shell_open_target(&system32_tool("compmgmt.msc"), "", "open")
        }
        WinXAction::Terminal => shell_open_target(&resolve_terminal_exe(), "", "open"),
        WinXAction::TerminalAdmin => shell_open_target(&resolve_terminal_exe(), "", "runas"),
        WinXAction::TaskManager => shell_open_target(&system32_tool("Taskmgr.exe"), "", "open"),
        WinXAction::Settings => shell_open_target("ms-settings:", "", "open"),
        WinXAction::FileExplorer => {
            let sys_root = std::env::var("SystemRoot")
                .or_else(|_| std::env::var("windir"))
                .unwrap_or_default();
            let exe = if sys_root.is_empty() {
                "explorer.exe".to_string()
            } else {
                PathBuf::from(sys_root)
                    .join("explorer.exe")
                    .to_string_lossy()
                    .to_string()
            };
            shell_open_target(&exe, "", "open");
        }
        WinXAction::Search => {
            let _ = send_key_combo(&[VK_LWIN, VK_S]);
        }
        WinXAction::Run => {
            let _ = send_key_combo(&[VK_LWIN, VK_R]);
        }
        WinXAction::SignOut => shell_open_target(&system32_tool("shutdown.exe"), "/l", "open"),
        WinXAction::Sleep => unsafe {
            let _ = SetSuspendState(0, 0, 0);
        },
        WinXAction::Shutdown => {
            shell_open_target(&system32_tool("shutdown.exe"), "/s /t 0", "open")
        }
        WinXAction::Restart => shell_open_target(&system32_tool("shutdown.exe"), "/r /t 0", "open"),
        WinXAction::Desktop => {
            let _ = send_key_combo(&[VK_LWIN, VK_D]);
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraySettingsAction {
    Network,
    Sound,
    Power,
    Bluetooth,
    DateAndTime,
    Notifications,
    TaskbarOverflow,
    TaskManager,
}

pub fn spawn_open_quick_settings() {
    std::thread::spawn(|| {
        let _ = send_key_combo(&[VK_LWIN, VK_A]);
        std::thread::sleep(std::time::Duration::from_millis(350));
        enforce_hidden_taskbar_if_enabled();
    });
}

pub fn spawn_open_notification_center() {
    std::thread::spawn(|| {
        let _ = send_key_combo(&[VK_LWIN, VK_N]);
        std::thread::sleep(std::time::Duration::from_millis(350));
        enforce_hidden_taskbar_if_enabled();
    });
}

pub(crate) fn compute_overflow_popup_pos(
    anchor_cx: i32,
    top_y: i32,
    ov_w: i32,
    ov_h: i32,
    mon_rect: RECT,
) -> (i32, i32) {
    let min_x = mon_rect.left + 8;
    let max_x = (mon_rect.right - ov_w - 8).max(min_x);
    let target_x = (anchor_cx - ov_w / 2).clamp(min_x, max_x);
    let target_y = (top_y - 8 - ov_h).max(mon_rect.top + 8);
    (target_x, target_y)
}

pub(crate) fn scale_overflow_dims_for_dpi(
    ov_w: i32,
    ov_h: i32,
    src_dpi: u32,
    dst_dpi: u32,
) -> (i32, i32) {
    let w = ov_w.max(40);
    let h = ov_h.max(40);
    let s = src_dpi.max(72);
    let d = dst_dpi.max(72);
    if s == d {
        (w, h)
    } else {
        let scaled_w = ((w as i64 * d as i64 + (s as i64 / 2)) / s as i64) as i32;
        let scaled_h = ((h as i64 * d as i64 + (s as i64 / 2)) / s as i64) as i32;
        (scaled_w.max(40), scaled_h.max(40))
    }
}

#[derive(Default)]
struct OverflowDpiAnchorState {
    expected_remap: Option<(i32, i32, i32, i32)>,
}

fn sync_overflow_child_bridges(ov: HWND) {
    let mut client_rc = RECT::default();
    if unsafe { GetClientRect(ov, &mut client_rc) }.is_err() {
        return;
    }
    let cw = client_rc.right - client_rc.left;
    let ch = client_rc.bottom - client_rc.top;
    if cw <= 0 || ch <= 0 {
        return;
    }
    let mut prev = HWND::default();
    loop {
        let child = unsafe {
            FindWindowExW(
                ov,
                prev,
                w!("Windows.UI.Composition.DesktopWindowContentBridge"),
                PCWSTR::null(),
            )
            .unwrap_or_default()
        };
        if child == HWND::default() {
            break;
        }
        let mut crc = RECT::default();
        if unsafe { GetWindowRect(child, &mut crc).is_ok() } {
            let cur_cw = crc.right - crc.left;
            let cur_ch = crc.bottom - crc.top;
            if (cur_cw - cw).abs() > 2 || (cur_ch - ch).abs() > 2 {
                unsafe {
                    let _ = SetWindowPos(
                        child,
                        HWND::default(),
                        0,
                        0,
                        cw,
                        ch,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
        prev = child;
    }
}

fn align_overflow_window_to_anchor(
    ov: HWND,
    anchor_cx: i32,
    top_y: i32,
    dpi_state: &mut OverflowDpiAnchorState,
) {
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(ov, &mut rc).is_ok() } {
        let cur_w = (rc.right - rc.left).max(40);
        let cur_h = (rc.bottom - rc.top).max(40);
        let mut mon_rect = RECT {
            left: 0,
            top: 0,
            right: anchor_cx + cur_w + 40,
            bottom: top_y + 40,
        };
        let mut dst_dpi = 96u32;
        unsafe {
            let pt = windows::Win32::Foundation::POINT {
                x: anchor_cx,
                y: top_y,
            };
            let hmon = windows::Win32::Graphics::Gdi::MonitorFromPoint(
                pt,
                windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
            );
            if !hmon.is_invalid() {
                dst_dpi = crate::system::display::get_dpi_for_monitor(hmon);
                let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO::default();
                mi.cbSize = size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32;
                if windows::Win32::Graphics::Gdi::GetMonitorInfoW(hmon, &mut mi).as_bool() {
                    mon_rect = mi.rcMonitor;
                }
            }
        }
        let src_dpi = crate::system::display::get_dpi_for_window(ov);
        let (target_w, target_h, need_resize) = if src_dpi != dst_dpi {
            let (sw, sh) = scale_overflow_dims_for_dpi(cur_w, cur_h, src_dpi, dst_dpi);
            dpi_state.expected_remap = Some((cur_w, cur_h, sw, sh));
            (sw, sh, true)
        } else if let Some((orig_w, orig_h, sw, sh)) = dpi_state.expected_remap {
            if (cur_w - orig_w).abs() <= 2 && (cur_h - orig_h).abs() <= 2 {
                // Explorer reset back to original unscaled pixel size while settling on target monitor
                (sw, sh, true)
            } else if (cur_w - sw).abs() > 4 || (cur_h - sh).abs() > 4 {
                // Overflow popup genuinely resized (e.g. app icon closed/added inside popup)
                dpi_state.expected_remap = None;
                (cur_w, cur_h, false)
            } else {
                (cur_w, cur_h, false)
            }
        } else {
            (cur_w, cur_h, false)
        };

        let (target_x, target_y) =
            compute_overflow_popup_pos(anchor_cx, top_y, target_w, target_h, mon_rect);
        if need_resize {
            unsafe {
                let _ = SetWindowPos(
                    ov,
                    HWND_TOPMOST,
                    target_x,
                    target_y,
                    target_w,
                    target_h,
                    SWP_NOACTIVATE,
                );
            }
            sync_overflow_child_bridges(ov);
        } else if (rc.left - target_x).abs() > 2 || (rc.top - target_y).abs() > 2 {
            unsafe {
                let _ = SetWindowPos(
                    ov,
                    HWND_TOPMOST,
                    target_x,
                    target_y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        if dpi_state.expected_remap.is_some() {
            sync_overflow_child_bridges(ov);
        }
    }
}

struct ComThreadGuard(bool);

impl ComThreadGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComThreadGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

enum TrayChevronProbe {
    Present,
    ConfirmedAbsent,
    Unknown,
}

fn monotonic_ms() -> u64 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

pub fn tray_has_hidden_icons() -> bool {
    TRAY_HAS_HIDDEN_ICONS.load(Ordering::Acquire)
}

struct ProbeInFlightGuard;

impl Drop for ProbeInFlightGuard {
    fn drop(&mut self) {
        TRAY_HIDDEN_PROBE_IN_FLIGHT.store(false, Ordering::Release);
    }
}

/// Asynchronously probes the Windows taskbar for the hidden-icons chevron button (`^`)
/// so Zone 1 can switch smoothly between Hidden Icons and Touch Keyboard with zero UI stall.
pub fn request_tray_hidden_icons_probe(notify_hwnd: HWND, force: bool) {
    let now_ms = monotonic_ms();
    let last_ms = TRAY_HIDDEN_LAST_PROBE_MS.load(Ordering::Acquire);
    if !force && last_ms != 0 && now_ms.saturating_sub(last_ms) < 1500 {
        return;
    }
    if TRAY_HIDDEN_PROBE_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    TRAY_HIDDEN_LAST_PROBE_MS.store(now_ms, Ordering::Release);
    let notify_raw = notify_hwnd.0 as usize;

    std::thread::spawn(move || {
        let _in_flight = ProbeInFlightGuard;
        let _com = ComThreadGuard::init();
        let uia: Option<IUIAutomation> =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
        let probe = find_taskbar_hwnd()
            .map(|tb| probe_tray_chevron(tb, uia.as_ref()))
            .unwrap_or(TrayChevronProbe::Unknown);
        let next_opt = match probe {
            TrayChevronProbe::Present => Some(true),
            TrayChevronProbe::ConfirmedAbsent => Some(false),
            TrayChevronProbe::Unknown => None,
        };
        if let Some(next) = next_opt {
            let prev = TRAY_HAS_HIDDEN_ICONS.swap(next, Ordering::AcqRel);
            if prev != next && notify_raw != 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(notify_raw as *mut _),
                        WM_APP_TRAY_HIDDEN_STATE,
                        WPARAM(next as usize),
                        LPARAM(0),
                    );
                }
            }
        }
    });
}

fn push_unique_lower(names: &mut Vec<String>, raw: &str) {
    let norm = raw.trim().to_lowercase();
    if !norm.is_empty() && !names.iter().any(|n| n == &norm) {
        names.push(norm);
    }
}

fn resolve_system_tray_resource_names(resource_key: &str, fallbacks: &[&str]) -> Vec<String> {
    let mut names = Vec::new();
    let sys_root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("windir"))
        .ok();
    if let Some(root) = sys_root {
        let apps_dir = PathBuf::from(root).join("SystemApps");
        if let Ok(entries) = fs::read_dir(apps_dir) {
            let mut out_buf = [0u16; 256];
            for entry in entries.flatten() {
                let fname = entry.file_name();
                let fname_str = fname.to_string_lossy();
                let pkg = if fname_str.starts_with("MicrosoftWindows.Client.Core_") {
                    Some("MicrosoftWindows.Client.Core")
                } else if fname_str.starts_with("MicrosoftWindows.Client.CBS_") {
                    Some("MicrosoftWindows.Client.CBS")
                } else {
                    None
                };
                if let Some(pkg_name) = pkg {
                    let pri_path = entry.path().join("resources.pri");
                    if pri_path.is_file() {
                        let uri = format!(
                            "@{{{}?ms-resource://{}/SystemTray/Resources/{}}}",
                            pri_path.to_string_lossy(),
                            pkg_name,
                            resource_key
                        );
                        let uri_w: Vec<u16> = uri
                            .encode_utf16()
                            .chain(std::iter::once(0))
                            .collect();
                        out_buf.fill(0);
                        if unsafe {
                            SHLoadIndirectString(PCWSTR(uri_w.as_ptr()), &mut out_buf, None)
                        }
                        .is_ok()
                        {
                            let len = out_buf
                                .iter()
                                .position(|&c| c == 0)
                                .unwrap_or(out_buf.len());
                            if len > 0 {
                                push_unique_lower(
                                    &mut names,
                                    &String::from_utf16_lossy(&out_buf[..len]),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    for fallback in fallbacks {
        push_unique_lower(&mut names, fallback);
    }
    names
}

fn resolve_localized_chevron_names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES
        .get_or_init(|| {
            resolve_system_tray_resource_names(
                "AutomationName_ChevronButton",
                &[
                    "show hidden icons",
                    "notification chevron",
                    "tampilkan ikon tersembunyi",
                ],
            )
        })
        .as_slice()
}

fn resolve_localized_touch_keyboard_names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES
        .get_or_init(|| {
            resolve_system_tray_resource_names(
                "AutomationName_TouchKeyboardButton",
                &["touch keyboard", "keyboard sentuh"],
            )
        })
        .as_slice()
}

pub(crate) fn is_touch_keyboard_uia_element(
    automation_id: &str,
    class_name: &str,
    name: &str,
    localized_kb_names: &[String],
) -> bool {
    if automation_id.eq_ignore_ascii_case("NotificationChevron")
        || class_name.to_ascii_lowercase().contains("chevron")
    {
        return false;
    }
    if automation_id == "SystemTrayIcon" || automation_id.is_empty() {
        let norm = name.trim().to_lowercase();
        if !norm.is_empty()
            && localized_kb_names
                .iter()
                .any(|c| norm == c.as_str() || norm.starts_with(c.as_str()))
        {
            return true;
        }
    }
    false
}

pub(crate) fn is_tray_chevron_uia_element(
    automation_id: &str,
    class_name: &str,
    name: &str,
    localized_chevron_names: &[String],
) -> bool {
    if automation_id.eq_ignore_ascii_case("NotificationChevron") {
        return true;
    }
    if class_name.to_ascii_lowercase().contains("chevron") {
        return true;
    }
    if automation_id == "SystemTrayIcon" || automation_id.is_empty() {
        let norm = name.trim().to_lowercase();
        if !norm.is_empty()
            && localized_chevron_names
                .iter()
                .any(|c| norm == c.as_str() || norm.starts_with(c.as_str()))
        {
            return true;
        }
    }
    false
}

fn probe_tray_chevron(tb: HWND, uia: Option<&IUIAutomation>) -> TrayChevronProbe {
    // 1. Windows 11 XAML taskbar: scan DesktopWindowContentBridge descendants via UIA.
    let bridge = unsafe {
        FindWindowExW(
            tb,
            HWND::default(),
            w!("Windows.UI.Composition.DesktopWindowContentBridge"),
            PCWSTR::null(),
        )
        .unwrap_or_default()
    };
    if bridge != HWND::default() {
        if let Some(uia) = uia {
            let localized = resolve_localized_chevron_names();
            let mut saw_system_tray_icon = false;
            let root_res = unsafe { uia.ElementFromHandle(bridge) };
            let cond_res = unsafe { uia.CreateTrueCondition() };
            if let (Ok(root), Ok(cond)) = (root_res, cond_res) {
                if let Ok(arr) = unsafe { root.FindAll(TreeScope_Descendants, &cond) } {
                    let count = unsafe { arr.Length().unwrap_or(0) };
                    for i in 0..count {
                        let Ok(el) = (unsafe { arr.GetElement(i) }) else {
                            continue;
                        };
                        let aid = unsafe { el.CurrentAutomationId() }
                            .map(|b| b.to_string())
                            .unwrap_or_default();
                        if aid == "SystemTrayIcon" {
                            saw_system_tray_icon = true;
                        }
                        let cls = unsafe { el.CurrentClassName() }
                            .map(|b| b.to_string())
                            .unwrap_or_default();
                        let name = unsafe { el.CurrentName() }
                            .map(|b| b.to_string())
                            .unwrap_or_default();
                        if is_tray_chevron_uia_element(&aid, &cls, &name, localized) {
                            let visible = match unsafe { el.CurrentBoundingRectangle() } {
                                Ok(rc) => rc.right > rc.left && rc.bottom > rc.top,
                                Err(_) => true,
                            };
                            if visible {
                                return TrayChevronProbe::Present;
                            }
                        }
                    }
                    if saw_system_tray_icon {
                        return TrayChevronProbe::ConfirmedAbsent;
                    }
                }
            }
        }
    }

    // 2. Windows 10 / legacy taskbar: check TrayNotifyWnd child Button WS_VISIBLE flag directly.
    let tray_notify = unsafe {
        FindWindowExW(
            tb,
            HWND::default(),
            w!("TrayNotifyWnd"),
            PCWSTR::null(),
        )
        .unwrap_or_default()
    };
    if tray_notify != HWND::default() {
        let btn = unsafe {
            FindWindowExW(
                tray_notify,
                HWND::default(),
                w!("Button"),
                PCWSTR::null(),
            )
            .unwrap_or_default()
        };
        if btn != HWND::default() {
            let is_vis = (unsafe { GetWindowLongW(btn, GWL_STYLE) } as u32 & WS_VISIBLE.0) != 0;
            return if is_vis {
                TrayChevronProbe::Present
            } else {
                TrayChevronProbe::ConfirmedAbsent
            };
        }
    }

    TrayChevronProbe::Unknown
}

pub fn spawn_toggle_hidden_icons_overflow(tray_anchor: Option<(i32, i32)>, notify_hwnd: HWND) {
    let notify_raw = notify_hwnd.0 as usize;
    if let Some(ov) = find_overflow_hwnd() {
        if unsafe { IsWindowVisible(ov).as_bool() } {
            OVERFLOW_WATCH_GEN.fetch_add(1, Ordering::SeqCst);
            unsafe {
                let _ = ShowWindowAsync(ov, SW_HIDE);
            }
            TASKBAR_SUPPRESS_HIDE.store(false, Ordering::SeqCst);
            enforce_hidden_taskbar_if_enabled();
            request_tray_hidden_icons_probe(notify_hwnd, true);
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(60));
                enforce_hidden_taskbar_if_enabled();
                std::thread::sleep(std::time::Duration::from_millis(80));
                if !TASKBAR_SUPPRESS_HIDE.load(Ordering::Acquire) {
                    enforce_hidden_taskbar_if_enabled();
                    restore_taskbar_ghost_mask();
                    restore_secondary_taskbar_ghost_masks();
                }
            });
            return;
        }
    }

    std::thread::spawn(move || {
        let watch_gen = OVERFLOW_WATCH_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        TASKBAR_SUPPRESS_HIDE.store(true, Ordering::SeqCst);

        let hidden_mode = TASKBAR_HIDDEN_ACTIVE.load(Ordering::Relaxed);
        let tb_for_mask = if hidden_mode { find_taskbar_hwnd() } else { None };
        if hidden_mode {
            // Pre-mask ALL secondary taskbars invisibly before touching Explorer primary taskbar,
            // preventing Monitor 2's Shell_SecondaryTrayWnd from popping visible during Win+B.
            apply_secondary_taskbar_ghost_masks();
        }
        if let Some(tb) = tb_for_mask {
            apply_taskbar_ghost_mask(tb);
            if !unsafe { IsWindowVisible(tb).as_bool() } {
                unsafe {
                    let _ = ShowWindowAsync(tb, SW_SHOWNOACTIVATE);
                }
                std::thread::sleep(std::time::Duration::from_millis(35));
            }
        }

        let _ = send_key_combo(&[VK_LWIN, VK_B]);
        std::thread::sleep(std::time::Duration::from_millis(95));
        let _ = send_key_combo(&[VK_RETURN]);
        if hidden_mode {
            apply_secondary_taskbar_ghost_masks();
            if let Some(tb) = tb_for_mask {
                apply_taskbar_ghost_mask(tb);
            }
        }

        let mut became_visible = false;
        for _ in 0..8 {
            if hidden_mode {
                hide_secondary_taskbars();
            }
            if is_tray_overflow_visible() {
                became_visible = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }

        if !became_visible {
            let _ = send_key_combo(&[VK_SPACE]);
            std::thread::sleep(std::time::Duration::from_millis(80));
            if hidden_mode {
                hide_secondary_taskbars();
            }
            became_visible = is_tray_overflow_visible();
        }

        if !became_visible {
            if let Some(ov) = find_overflow_hwnd() {
                unsafe {
                    let _ = ShowWindowAsync(ov, SW_SHOW);
                    let _ = SetForegroundWindow(ov);
                }
                std::thread::sleep(std::time::Duration::from_millis(60));
                if hidden_mode {
                    hide_secondary_taskbars();
                }
                became_visible = is_tray_overflow_visible();
            }
        }

        let mut dpi_state = OverflowDpiAnchorState::default();
        if became_visible {
            if hidden_mode {
                if let Some(tb) = tb_for_mask {
                    apply_taskbar_ghost_mask(tb);
                }
                apply_secondary_taskbar_ghost_masks();
            }
            if let Some((anchor_cx, top_y)) = tray_anchor {
                if let Some(ov) = find_overflow_hwnd() {
                    align_overflow_window_to_anchor(ov, anchor_cx, top_y, &mut dpi_state);
                }
                for settle_ms in [35u64, 85u64] {
                    std::thread::sleep(std::time::Duration::from_millis(settle_ms));
                    if OVERFLOW_WATCH_GEN.load(Ordering::SeqCst) != watch_gen
                        || !is_tray_overflow_visible()
                    {
                        break;
                    }
                    if let Some(ov) = find_overflow_hwnd() {
                        align_overflow_window_to_anchor(ov, anchor_cx, top_y, &mut dpi_state);
                    }
                }
            }
        } else {
            request_tray_hidden_icons_probe(HWND(notify_raw as *mut _), true);
            std::thread::sleep(std::time::Duration::from_millis(300));
        }

        for _ in 0..750 {
            if OVERFLOW_WATCH_GEN.load(Ordering::SeqCst) != watch_gen {
                return;
            }
            if hidden_mode {
                hide_secondary_taskbars();
            }
            if !is_tray_overflow_visible() {
                break;
            }
            if let (Some(ov), Some((anchor_cx, top_y))) = (find_overflow_hwnd(), tray_anchor) {
                align_overflow_window_to_anchor(ov, anchor_cx, top_y, &mut dpi_state);
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }

        if OVERFLOW_WATCH_GEN.load(Ordering::SeqCst) == watch_gen {
            request_tray_hidden_icons_probe(HWND(notify_raw as *mut _), true);
            TASKBAR_SUPPRESS_HIDE.store(false, Ordering::SeqCst);
            enforce_hidden_taskbar_if_enabled();
            std::thread::sleep(std::time::Duration::from_millis(120));
            if OVERFLOW_WATCH_GEN.load(Ordering::SeqCst) == watch_gen {
                enforce_hidden_taskbar_if_enabled();
                std::thread::sleep(std::time::Duration::from_millis(80));
                if OVERFLOW_WATCH_GEN.load(Ordering::SeqCst) == watch_gen
                    && !TASKBAR_SUPPRESS_HIDE.load(Ordering::Acquire)
                {
                    enforce_hidden_taskbar_if_enabled();
                    restore_taskbar_ghost_mask();
                    restore_secondary_taskbar_ghost_masks();
                }
            }
        }
    });
}

const CLSID_UI_HOST_NO_LAUNCH: windows::core::GUID =
    windows::core::GUID::from_u128(0x4ce576fa_83dc_4f88_951c_9d0782b4e376);
const IID_ITIP_INVOCATION: windows::core::GUID =
    windows::core::GUID::from_u128(0x37c994e7_432b_4834_a2f7_dce1f13b834b);

#[repr(C)]
struct ITipInvocationVtbl {
    _query_interface: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
    toggle: unsafe extern "system" fn(*mut core::ffi::c_void, HWND) -> windows::core::HRESULT,
}

fn is_touch_keyboard_open() -> bool {
    unsafe {
        CoCreateInstance::<_, IFrameworkInputPane>(
            &FrameworkInputPane,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .and_then(|pane| pane.Location())
        .map(|rc| rc.right > rc.left && rc.bottom > rc.top)
        .unwrap_or(false)
    }
}

fn wait_for_touch_keyboard_state(expected_open: bool, attempts: usize, step_ms: u64) -> bool {
    for _ in 0..attempts {
        if is_touch_keyboard_open() == expected_open {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(step_ms));
    }
    is_touch_keyboard_open() == expected_open
}

unsafe fn try_toggle_touch_keyboard_com(target_hwnd: HWND) -> bool {
    let ctx = CLSCTX_LOCAL_SERVER | CLSCTX_INPROC_SERVER;
    let Ok(unk) = (unsafe {
        CoCreateInstance::<_, windows::core::IUnknown>(&CLSID_UI_HOST_NO_LAUNCH, None, ctx)
    }) else {
        return false;
    };
    let mut tip_ptr: *mut core::ffi::c_void = null_mut();
    let hr = unsafe { unk.query(&IID_ITIP_INVOCATION, &mut tip_ptr) };
    if hr.0 < 0 || tip_ptr.is_null() {
        return false;
    }
    let vtbl = unsafe { &**(tip_ptr as *const *const ITipInvocationVtbl) };
    let hwnd = if target_hwnd == HWND::default() {
        unsafe { GetDesktopWindow() }
    } else {
        target_hwnd
    };
    let toggle_hr = unsafe { (vtbl.toggle)(tip_ptr, hwnd) };
    let _ = unsafe { (vtbl.release)(tip_ptr) };
    toggle_hr.0 >= 0
}

fn try_invoke_taskbar_touch_keyboard() -> bool {
    let Some(tb) = find_taskbar_hwnd() else {
        return false;
    };
    let bridge = unsafe {
        FindWindowExW(
            tb,
            HWND::default(),
            w!("Windows.UI.Composition.DesktopWindowContentBridge"),
            PCWSTR::null(),
        )
        .unwrap_or_default()
    };
    if bridge == HWND::default() {
        return false;
    }
    let Ok(uia) = (unsafe {
        CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    }) else {
        return false;
    };
    let Ok(root) = (unsafe { uia.ElementFromHandle(bridge) }) else {
        return false;
    };
    let Ok(cond) = (unsafe { uia.CreateTrueCondition() }) else {
        return false;
    };
    let Ok(arr) = (unsafe { root.FindAll(TreeScope_Descendants, &cond) }) else {
        return false;
    };
    let localized = resolve_localized_touch_keyboard_names();
    let count = unsafe { arr.Length().unwrap_or(0) };
    for i in 0..count {
        let Ok(el) = (unsafe { arr.GetElement(i) }) else {
            continue;
        };
        let aid = unsafe { el.CurrentAutomationId() }
            .map(|b| b.to_string())
            .unwrap_or_default();
        let cls = unsafe { el.CurrentClassName() }
            .map(|b| b.to_string())
            .unwrap_or_default();
        let name = unsafe { el.CurrentName() }
            .map(|b| b.to_string())
            .unwrap_or_default();
        if is_touch_keyboard_uia_element(&aid, &cls, &name, localized) {
            if let Ok(pat) = unsafe {
                el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            } {
                if unsafe { pat.Invoke() }.is_ok() {
                    return true;
                }
            }
        }
    }
    false
}

pub fn spawn_toggle_virtual_keyboard(notify_hwnd: HWND) {
    if VIRTUAL_KB_TOGGLE_IN_FLIGHT
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let notify_raw = notify_hwnd.0 as usize;
    std::thread::spawn(move || {
        let _guard = VirtualKbToggleGuard;
        let _com = ComApartmentGuard::enter();

        // Allow WM_LBUTTONUP mouse-click processing to settle before toggling the touch keyboard.
        std::thread::sleep(std::time::Duration::from_millis(30));

        let was_open = is_touch_keyboard_open();
        let want_open = !was_open;
        let desktop = unsafe { GetDesktopWindow() };
        let fg = unsafe { GetForegroundWindow() };

        // Tier 1: Direct COM ITipInvocation::Toggle (Desktop HWND, then foreground HWND).
        let mut ok = unsafe { try_toggle_touch_keyboard_com(desktop) }
            && wait_for_touch_keyboard_state(want_open, 5, 45);
        if !ok && fg != HWND::default() && fg != desktop {
            let _ = unsafe { try_toggle_touch_keyboard_com(fg) };
            ok = wait_for_touch_keyboard_state(want_open, 4, 45);
        }

        // Tier 2: Native Windows 11 taskbar "Touch Keyboard" UIA InvokePattern (works while SW_HIDE).
        if !ok && is_touch_keyboard_open() != want_open && try_invoke_taskbar_touch_keyboard() {
            ok = wait_for_touch_keyboard_state(want_open, 6, 50);
        }

        // Tier 3: Launch TabTip.exe via ShellExecuteW (required because TabTip has uiAccess="true";
        // CreateProcessW / Command::new fails with ERROR_ELEVATION_REQUIRED 740) and retry COM Toggle.
        if !ok && want_open && !is_touch_keyboard_open() {
            if let Ok(common_pf) = std::env::var("CommonProgramFiles") {
                let tabtip = PathBuf::from(common_pf)
                    .join("microsoft shared")
                    .join("ink")
                    .join("TabTip.exe");
                if tabtip.is_file() {
                    shell_open_target(&tabtip.to_string_lossy(), "", "open");
                    for _ in 0..4 {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        if is_touch_keyboard_open() {
                            break;
                        }
                        let _ = unsafe { try_toggle_touch_keyboard_com(desktop) };
                        if wait_for_touch_keyboard_state(true, 3, 50) {
                            break;
                        }
                    }
                }
            }
        }

        // Tier 4: Ultimate OSK shortcut fallback when opening.
        if want_open && !is_touch_keyboard_open() {
            let _ = send_key_combo(&[VK_LWIN, VK_CONTROL, VK_O]);
        }

        enforce_hidden_taskbar_if_enabled();
        request_tray_hidden_icons_probe(HWND(notify_raw as *mut _), true);
    });
}

pub fn spawn_adjust_volume_step(up: bool) {
    std::thread::spawn(move || {
        let vk = if up { VK_VOLUME_UP } else { VK_VOLUME_DOWN };
        let _ = send_key_combo(&[vk]);
    });
}

pub fn spawn_toggle_volume_mute() {
    std::thread::spawn(|| {
        let _ = send_key_combo(&[VK_VOLUME_MUTE]);
    });
}

pub fn spawn_tray_settings_action(action: TraySettingsAction) {
    std::thread::spawn(move || match action {
        TraySettingsAction::Network => shell_open_target("ms-settings:network", "", "open"),
        TraySettingsAction::Sound => shell_open_target("ms-settings:sound", "", "open"),
        TraySettingsAction::Power => shell_open_target("ms-settings:powersleep", "", "open"),
        TraySettingsAction::Bluetooth => shell_open_target("ms-settings:bluetooth", "", "open"),
        TraySettingsAction::DateAndTime => shell_open_target("ms-settings:dateandtime", "", "open"),
        TraySettingsAction::Notifications => {
            shell_open_target("ms-settings:notifications", "", "open")
        }
        TraySettingsAction::TaskbarOverflow => shell_open_target("ms-settings:taskbar", "", "open"),
        TraySettingsAction::TaskManager => {
            shell_open_target(&system32_tool("Taskmgr.exe"), "", "open")
        }
    });
}

fn shell_open_target(target: &str, args: &str, verb: &str) {
    let clean_target = sanitize_single_line(target);
    if clean_target.is_empty() {
        return;
    }
    let _com = ComApartmentGuard::enter();
    let op = to_wide_null(verb);
    let file = to_wide_null(&clean_target);
    let args_w = if args.trim().is_empty() {
        None
    } else {
        Some(to_wide_null(args.trim()))
    };
    let params_pcwstr = args_w
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR::null());

    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            params_pcwstr,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

// =========================================================================
// High-Res 64x64 + Pre-Baked Resting Icon Cache
// =========================================================================

#[derive(Clone)]
pub struct CachedDockIcon {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    pub mip64_pixels: Vec<u32>,
    pub rest_size: usize,
    pub rest_pixels: Vec<u32>,
}

pub struct DockIconCache {
    entries: HashMap<String, CachedDockIcon>,
    order: Vec<String>,
}

impl DockIconCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: Vec::new(),
        }
    }

    pub fn get_or_load(&mut self, item: &DockItem, base_icon_px: u32) -> &CachedDockIcon {
        let target_rest = base_icon_px.max(16) as usize;
        if !self.entries.contains_key(&item.icon_key) {
            if self.entries.len() >= MAX_CACHED_ICONS {
                if let Some(oldest) = self.order.first().cloned() {
                    self.order.remove(0);
                    self.entries.remove(&oldest);
                }
            }
            let mut loaded = load_dock_icon(item);
            crate::render::buffer::premultiply_argb_inplace(&mut loaded.pixels);
            // Supersample 256px masters down to 96px with exact box-area averaging to eliminate
            // diagonal aliasing while keeping cached memory compact (~36 KB per icon).
            if loaded.width > 96 || loaded.height > 96 {
                let ds_w = 96.min(loaded.width);
                let ds_h = 96.min(loaded.height);
                loaded.pixels = resample_icon_premul_area(
                    &loaded.pixels,
                    loaded.width,
                    loaded.height,
                    ds_w,
                    ds_h,
                );
                loaded.width = ds_w;
                loaded.height = ds_h;
            }
            loaded.mip64_pixels = resample_icon_premul_area(
                &loaded.pixels,
                loaded.width,
                loaded.height,
                64,
                64,
            );
            loaded.rest_size = target_rest;
            loaded.rest_pixels = resample_icon_premul_area(
                &loaded.pixels,
                loaded.width,
                loaded.height,
                target_rest,
                target_rest,
            );
            self.order.push(item.icon_key.clone());
            self.entries.insert(item.icon_key.clone(), loaded);
        }
        let entry = self
            .entries
            .get_mut(&item.icon_key)
            .expect("inserted icon must exist");
        if entry.rest_size != target_rest {
            entry.rest_size = target_rest;
            entry.rest_pixels = resample_icon_premul_area(
                &entry.pixels,
                entry.width,
                entry.height,
                target_rest,
                target_rest,
            );
        }
        entry
    }

    pub fn get_cached(&self, icon_key: &str) -> Option<(Vec<u32>, usize, usize)> {
        self.entries
            .get(icon_key)
            .map(|e| (e.pixels.clone(), e.width, e.height))
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}

fn path_ext_lower(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_pe_icon_file(path: &str) -> bool {
    matches!(
        path_ext_lower(path).as_str(),
        "exe" | "dll" | "ico" | "cpl" | "icl" | "ocx" | "scr"
    )
}

fn is_dll_icon_container(path: &str) -> bool {
    matches!(path_ext_lower(path).as_str(), "dll" | "cpl" | "icl" | "ocx")
}

fn is_exe_file(path: &str) -> bool {
    path_ext_lower(path) == "exe"
}

fn parse_grp_icon_dir_max_dim(hmod: isize, res_name: PCWSTR) -> u32 {
    const RT_GROUP_ICON: usize = 14;
    unsafe {
        let hr = FindResourceW(hmod, res_name, PCWSTR(RT_GROUP_ICON as *const u16));
        if hr == 0 {
            return 0;
        }
        let sz = SizeofResource(hmod, hr) as usize;
        if sz < 6 {
            return 0;
        }
        let hglobal = LoadResource(hmod, hr);
        if hglobal == 0 {
            return 0;
        }
        let ptr = LockResource(hglobal) as *const u8;
        if ptr.is_null() {
            return 0;
        }
        let bytes = std::slice::from_raw_parts(ptr, sz);
        let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
        let mut max_dim = 0u32;
        for i in 0..count {
            let off = 6 + i * 14;
            if off + 14 > sz {
                break;
            }
            let bw = if bytes[off] == 0 {
                256u32
            } else {
                bytes[off] as u32
            };
            let bh = if bytes[off + 1] == 0 {
                256u32
            } else {
                bytes[off + 1] as u32
            };
            max_dim = max_dim.max(bw).max(bh);
        }
        max_dim
    }
}

struct EnumIconGroupState {
    target_index: Option<usize>,
    total: usize,
    max_dim: u32,
}

unsafe extern "system" fn enum_icon_group_proc(
    hmod: isize,
    _res_type: PCWSTR,
    res_name: PCWSTR,
    lparam: LPARAM,
) -> BOOL {
    let state = unsafe { &mut *(lparam.0 as *mut EnumIconGroupState) };
    if state.target_index == Some(state.total) {
        state.max_dim = parse_grp_icon_dir_max_dim(hmod, res_name);
    }
    state.total += 1;
    BOOL(1)
}

fn inspect_pe_icon_group(path: &str, icon_index: i32) -> Option<(usize, u32)> {
    const LOAD_LIBRARY_AS_DATAFILE: u32 = 0x0000_0002;
    const LOAD_LIBRARY_AS_IMAGE_RESOURCE: u32 = 0x0000_0020;
    const RT_GROUP_ICON: usize = 14;

    let wide = to_wide_null(path);
    unsafe {
        let mut hmod = LoadLibraryExW(
            PCWSTR(wide.as_ptr()),
            HANDLE::default(),
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        );
        if hmod == 0 {
            hmod = LoadLibraryExW(
                PCWSTR(wide.as_ptr()),
                HANDLE::default(),
                LOAD_LIBRARY_AS_DATAFILE,
            );
        }
        if hmod == 0 {
            return None;
        }

        let mut state = EnumIconGroupState {
            target_index: if icon_index >= 0 {
                Some(icon_index as usize)
            } else {
                None
            },
            total: 0,
            max_dim: 0,
        };
        if icon_index < 0 {
            let res_id = icon_index.unsigned_abs() as usize as *const u16;
            state.max_dim = parse_grp_icon_dir_max_dim(hmod, PCWSTR(res_id));
        }
        let _ = EnumResourceNamesW(
            hmod,
            PCWSTR(RT_GROUP_ICON as *const u16),
            Some(enum_icon_group_proc),
            LPARAM(&mut state as *mut _ as isize),
        );
        if icon_index < 0 && state.total == 0 && state.max_dim > 0 {
            state.total = 1;
        }
        let _ = FreeLibrary(hmod);
        Some((state.total, state.max_dim))
    }
}

fn extract_pe_icon_argb(path: &str, icon_index: i32, size_px: i32) -> Option<CachedDockIcon> {
    let wide = to_wide_null(path);
    let mut hicon = HICON::default();
    let mut icon_id = 0u32;
    let extracted = unsafe {
        PrivateExtractIconsW(
            PCWSTR(wide.as_ptr()),
            icon_index,
            size_px,
            size_px,
            &mut hicon,
            &mut icon_id,
            1,
            0,
        )
    };
    if extracted == 0 || extracted == u32::MAX || hicon.is_invalid() {
        return None;
    }
    let res = read_hicon_argb(hicon);
    unsafe {
        let _ = DestroyIcon(hicon);
    }
    res
}

pub(crate) fn is_shell_framed_small_icon(pixels: &[u32], w: usize, h: usize) -> bool {
    if w < 64 || h < 64 || pixels.len() < w * h {
        return false;
    }
    let mut top_hits = 0usize;
    let mut bot_hits = 0usize;
    for x in 4..w - 4 {
        if ((pixels[x] >> 24) & 0xFF) > 10
            || ((pixels[w + x] >> 24) & 0xFF) > 10
            || ((pixels[2 * w + x] >> 24) & 0xFF) > 10
        {
            top_hits += 1;
        }
        if ((pixels[(h - 1) * w + x] >> 24) & 0xFF) > 10
            || ((pixels[(h - 2) * w + x] >> 24) & 0xFF) > 10
            || ((pixels[(h - 3) * w + x] >> 24) & 0xFF) > 10
        {
            bot_hits += 1;
        }
    }
    let mut left_hits = 0usize;
    let mut right_hits = 0usize;
    for y in 4..h - 4 {
        let row = y * w;
        if ((pixels[row] >> 24) & 0xFF) > 10
            || ((pixels[row + 1] >> 24) & 0xFF) > 10
            || ((pixels[row + 2] >> 24) & 0xFF) > 10
        {
            left_hits += 1;
        }
        if ((pixels[row + (w - 1)] >> 24) & 0xFF) > 10
            || ((pixels[row + (w - 2)] >> 24) & 0xFF) > 10
            || ((pixels[row + (w - 3)] >> 24) & 0xFF) > 10
        {
            right_hits += 1;
        }
    }
    let span_x = w - 8;
    let span_y = h - 8;
    let has_border = top_hits * 100 >= span_x * 85
        && bot_hits * 100 >= span_x * 85
        && left_hits * 100 >= span_y * 85
        && right_hits * 100 >= span_y * 85;

    let pad = (w / 32).max(6);
    if pad * 2 >= w || pad * 2 >= h {
        return false;
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for y in pad..h - pad {
        let row = y * w;
        for x in pad..w - pad {
            if ((pixels[row + x] >> 24) & 0xFF) > 12 {
                found = true;
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }
    if !found || max_x < min_x || max_y < min_y {
        return false;
    }
    let iw = max_x - min_x + 1;
    let ih = max_y - min_y + 1;

    (has_border && iw * 100 <= w * 55 && ih * 100 <= h * 55)
        || (!has_border && iw * 100 <= w * 40 && ih * 100 <= h * 40)
}

pub(crate) fn crop_inner_icon_square(pixels: &[u32], w: usize, h: usize) -> Option<CachedDockIcon> {
    if w < 16 || h < 16 || pixels.len() < w * h {
        return None;
    }
    let pad = (w / 32).max(6);
    if pad * 2 >= w || pad * 2 >= h {
        return None;
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for y in pad..h - pad {
        let row = y * w;
        for x in pad..w - pad {
            if ((pixels[row + x] >> 24) & 0xFF) > 12 {
                found = true;
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }
    if !found || max_x < min_x || max_y < min_y {
        return None;
    }
    let iw = max_x - min_x + 1;
    let ih = max_y - min_y + 1;
    if iw < 4 || ih < 4 {
        return None;
    }
    let max_span = iw.max(ih);
    let margin = (max_span / 16).max(2);
    let side = (max_span + margin * 2).min(w.min(h));
    let dst_x0 = (side.saturating_sub(iw)) / 2;
    let dst_y0 = (side.saturating_sub(ih)) / 2;
    let mut out = vec![0u32; side * side];
    for ry in 0..ih {
        let dy = dst_y0 + ry;
        if dy >= side {
            break;
        }
        let src_row = (min_y + ry) * w;
        let dst_row = dy * side;
        for rx in 0..iw {
            let dx = dst_x0 + rx;
            if dx >= side {
                break;
            }
            out[dst_row + dx] = pixels[src_row + min_x + rx];
        }
    }
    Some(CachedDockIcon {
        width: side,
        height: side,
        pixels: out,
        mip64_pixels: Vec::new(),
        rest_size: 0,
        rest_pixels: Vec::new(),
    })
}

fn extract_best_shell_icon(path: &str, pe_fallback: Option<(&str, i32)>) -> Option<CachedDockIcon> {
    let icon = extract_shell_item_icon(path, 256)?;
    if !is_shell_framed_small_icon(&icon.pixels, icon.width, icon.height) {
        return Some(icon);
    }

    if let Some((pe_path, pe_idx)) = pe_fallback {
        if let Some((_, max_dim)) = inspect_pe_icon_group(pe_path, pe_idx) {
            if max_dim >= 64 {
                if let Some(pe_icon) = extract_pe_icon_argb(pe_path, pe_idx, 256) {
                    if !is_shell_framed_small_icon(&pe_icon.pixels, pe_icon.width, pe_icon.height) {
                        return Some(pe_icon);
                    }
                }
            }
        }
    }

    if let Some(i48) = extract_shell_item_icon(path, 48) {
        if !is_shell_framed_small_icon(&i48.pixels, i48.width, i48.height) {
            return Some(i48);
        }
    }
    if let Some(i32_ico) = extract_shell_item_icon(path, 32) {
        if !is_shell_framed_small_icon(&i32_ico.pixels, i32_ico.width, i32_ico.height) {
            return Some(i32_ico);
        }
    }

    crop_inner_icon_square(&icon.pixels, icon.width, icon.height).or(Some(icon))
}

fn load_dock_icon(item: &DockItem) -> CachedDockIcon {
    let exists_or_shell = |p: &str| {
        !p.is_empty() && (p.to_ascii_lowercase().starts_with("shell:") || Path::new(p).exists())
    };
    let is_pwa = item.id.starts_with("run:pwa:")
        || item.icon_key.starts_with("run:pwa:")
        || item.args.to_ascii_lowercase().contains("--app=");

    // 1. Explicit non-zero icon_index or DLL/CPL/ICL/OCX icon container
    if !item.icon_path.is_empty()
        && Path::new(&item.icon_path).exists()
        && is_pe_icon_file(&item.icon_path)
        && (item.icon_index != 0 || is_dll_icon_container(&item.icon_path))
    {
        let req_sz = match inspect_pe_icon_group(&item.icon_path, item.icon_index) {
            Some((_, m)) if m >= 64 => 256,
            Some((_, m)) if m >= 48 => 48,
            Some((_, m)) if m > 0 => 32,
            _ => 256,
        };
        if let Some(icon) = extract_pe_icon_argb(&item.icon_path, item.icon_index, req_sz) {
            return icon;
        }
    }

    // 2. Standalone PWAs (e.g. YouTube app window) carry their site icon on the window HICON
    // or on their AppsFolder / .ico source, whereas host browsers carry the browser icon.
    if is_pwa && !item.hwnds.is_empty() {
        if exists_or_shell(&item.icon_path)
            && (item.icon_path.to_ascii_lowercase().starts_with("shell:")
                || item.icon_path.to_ascii_lowercase().ends_with(".ico"))
        {
            if let Some(icon) = extract_best_shell_icon(&item.icon_path, None) {
                return icon;
            }
        }
        for &raw in &item.hwnds {
            if let Some(icon) = extract_window_hicon_argb(HWND(raw as *mut _)) {
                return icon;
            }
        }
    }

    // 3. Running .exe with 0 embedded PE icon groups (launcher / WinUI3 / scripting hosts):
    // prefer the live window HICON over Shell's generic white-window executable icon.
    if !item.hwnds.is_empty()
        && is_exe_file(&item.icon_path)
        && Path::new(&item.icon_path).exists()
        && matches!(inspect_pe_icon_group(&item.icon_path, 0), Some((0, _)))
    {
        for &raw in &item.hwnds {
            if let Some(icon) = extract_window_hicon_argb(HWND(raw as *mut _)) {
                return icon;
            }
        }
    }

    // 4. Primary icon_path via Shell image factory with framed-small-icon rescue
    let pe_fallback = if is_pe_icon_file(&item.icon_path) && Path::new(&item.icon_path).exists() {
        Some((item.icon_path.as_str(), item.icon_index))
    } else if is_pe_icon_file(&item.target_path) && Path::new(&item.target_path).exists() {
        Some((item.target_path.as_str(), 0))
    } else {
        None
    };

    if exists_or_shell(&item.icon_path) {
        if let Some(icon) = extract_best_shell_icon(&item.icon_path, pe_fallback) {
            return icon;
        }
    }

    // 5. Secondary target_path via Shell image factory
    if item.target_path != item.icon_path && exists_or_shell(&item.target_path) {
        if let Some(icon) = extract_best_shell_icon(&item.target_path, pe_fallback) {
            return icon;
        }
    }

    // 6. Window HICON, SHGetFileInfoW, and monogram tile fallbacks
    if !item.hwnds.is_empty() {
        for &raw in &item.hwnds {
            if let Some(icon) = extract_window_hicon_argb(HWND(raw as *mut _)) {
                return icon;
            }
        }
    }
    if Path::new(&item.target_path).exists() {
        if let Some(icon) = extract_shgetfileinfo_icon(&item.target_path) {
            return icon;
        }
    }
    if !item.icon_path.is_empty() && Path::new(&item.icon_path).exists() {
        if let Some(icon) = extract_shgetfileinfo_icon(&item.icon_path) {
            return icon;
        }
    }
    build_monogram_tile(&item.label)
}

fn extract_shell_item_icon(path: &str, size_px: i32) -> Option<CachedDockIcon> {
    let wide = to_wide_null(path);
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbm = factory
            .GetImage(
                SIZE {
                    cx: size_px,
                    cy: size_px,
                },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .or_else(|_| {
                factory.GetImage(
                    SIZE {
                        cx: size_px,
                        cy: size_px,
                    },
                    SIIGBF_ICONONLY,
                )
            })
            .ok()?;
        let res = read_hbitmap_argb(hbm, None);
        let _ = DeleteObject(hbm);
        res
    }
}

fn try_copy_read_hicon(raw_icon: usize) -> Option<CachedDockIcon> {
    if raw_icon == 0 {
        return None;
    }
    unsafe {
        let hicon = HICON(raw_icon as *mut _);
        if let Ok(copied) = CopyIcon(hicon) {
            let res = read_hicon_argb(copied);
            let _ = DestroyIcon(copied);
            return res;
        }
        read_hicon_argb(hicon)
    }
}

fn keep_larger_icon(best: &mut Option<CachedDockIcon>, cand: Option<CachedDockIcon>) {
    if let Some(c) = cand {
        let replace = match best {
            None => true,
            Some(prev) => c.width.max(c.height) > prev.width.max(prev.height),
        };
        if replace {
            *best = Some(c);
        }
    }
}

fn extract_window_hicon_argb(hwnd: HWND) -> Option<CachedDockIcon> {
    unsafe {
        let mut best: Option<CachedDockIcon> = None;

        let mut big_icon = 0usize;
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(1), // ICON_BIG
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            40,
            Some(&mut big_icon),
        );
        keep_larger_icon(&mut best, try_copy_read_hicon(big_icon));
        if best.as_ref().map(|i| i.width >= 48).unwrap_or(false) {
            return best;
        }

        let class_big = GetClassLongPtrW(hwnd, GCLP_HICON);
        keep_larger_icon(&mut best, try_copy_read_hicon(class_big));
        if best.as_ref().map(|i| i.width >= 32).unwrap_or(false) {
            return best;
        }

        let mut small2 = 0usize;
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(2), // ICON_SMALL2
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            40,
            Some(&mut small2),
        );
        keep_larger_icon(&mut best, try_copy_read_hicon(small2));

        if best.is_none() {
            let mut small = 0usize;
            let _ = SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(0), // ICON_SMALL
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                40,
                Some(&mut small),
            );
            keep_larger_icon(&mut best, try_copy_read_hicon(small));
        }

        if best.is_none() {
            let class_sm = GetClassLongPtrW(hwnd, GCLP_HICONSM);
            keep_larger_icon(&mut best, try_copy_read_hicon(class_sm));
        }

        best
    }
}

fn extract_shgetfileinfo_icon(path: &str) -> Option<CachedDockIcon> {
    let wide = to_wide_null(path);
    let mut shfi = SHFILEINFOW::default();
    unsafe {
        let ok = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            Default::default(),
            Some(&mut shfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok != 0 && !shfi.hIcon.is_invalid() {
            let res = read_hicon_argb(shfi.hIcon);
            let _ = DestroyIcon(shfi.hIcon);
            return res;
        }
    }
    None
}

fn read_hicon_argb(hicon: HICON) -> Option<CachedDockIcon> {
    unsafe {
        let mut info = ICONINFO::default();
        if GetIconInfo(hicon, &mut info).is_err() {
            return None;
        }
        let mask_opt = if !info.hbmMask.is_invalid() {
            Some(info.hbmMask)
        } else {
            None
        };
        let res = if !info.hbmColor.is_invalid() {
            read_hbitmap_argb(info.hbmColor, mask_opt)
        } else {
            None
        };
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask);
        }
        res
    }
}

fn read_hbitmap_argb(hbm: HBITMAP, mask_hbm: Option<HBITMAP>) -> Option<CachedDockIcon> {
    unsafe {
        let mut bmp = BITMAP::default();
        if GetObjectW(
            hbm,
            size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut _),
        ) == 0
        {
            return None;
        }
        let w = bmp.bmWidth.max(0) as usize;
        let h = bmp.bmHeight.abs() as usize;
        if w == 0 || h == 0 || w > 512 || h > 512 {
            return None;
        }

        let hdc = CreateCompatibleDC(HDC::default());
        if hdc.is_invalid() {
            return None;
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u32; w * h];
        let lines = GetDIBits(
            hdc,
            hbm,
            0,
            h as u32,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        let has_any_alpha = pixels.iter().any(|&p| (p >> 24) != 0);
        if lines != 0 && !has_any_alpha {
            if let Some(mhbm) = mask_hbm {
                let mut mask_px = vec![0u32; w * h];
                let mlines = GetDIBits(
                    hdc,
                    mhbm,
                    0,
                    h as u32,
                    Some(mask_px.as_mut_ptr() as *mut _),
                    &mut bmi,
                    DIB_RGB_COLORS,
                );
                if mlines != 0 {
                    for (px, &m) in pixels.iter_mut().zip(mask_px.iter()) {
                        // In Win32 ICONINFO hbmMask, 0 = opaque icon foreground, 1/white = transparent
                        if (m & 0x00FF_FFFF) == 0 {
                            *px |= 0xFF00_0000;
                        } else {
                            *px &= 0x00FF_FFFF;
                        }
                    }
                }
            }
        }
        let _ = DeleteDC(hdc);
        if lines == 0 {
            return None;
        }

        normalize_argb_icon_pixels(&mut pixels);
        if pixels.iter().all(|&p| (p >> 24) == 0) {
            return None;
        }

        Some(CachedDockIcon {
            width: w,
            height: h,
            pixels,
            mip64_pixels: Vec::new(),
            rest_size: 0,
            rest_pixels: Vec::new(),
        })
    }
}

fn normalize_argb_icon_pixels(pixels: &mut [u32]) {
    let has_any_alpha = pixels.iter().any(|&p| (p >> 24) != 0);
    if !has_any_alpha {
        for p in pixels.iter_mut() {
            if (*p & 0x00FF_FFFF) != 0 {
                *p |= 0xFF00_0000;
            }
        }
        return;
    }

    // Detect if bitmap carries premultiplied semi-transparent edges (RGB never exceeds A)
    let mut saw_semi = false;
    let mut all_rgb_le_alpha = true;
    for &p in pixels.iter() {
        let a = (p >> 24) & 0xFF;
        if a > 0 && a < 255 {
            saw_semi = true;
            let r = (p >> 16) & 0xFF;
            let g = (p >> 8) & 0xFF;
            let b = p & 0xFF;
            if r > a || g > a || b > a {
                all_rgb_le_alpha = false;
                break;
            }
        }
    }

    if saw_semi && all_rgb_le_alpha {
        for p in pixels.iter_mut() {
            let a = (*p >> 24) & 0xFF;
            if a > 0 && a < 255 {
                let r = ((((*p >> 16) & 0xFF) * 255) / a).min(255);
                let g = ((((*p >> 8) & 0xFF) * 255) / a).min(255);
                let b = (((*p & 0xFF) * 255) / a).min(255);
                *p = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }
}

fn build_monogram_tile(label: &str) -> CachedDockIcon {
    let size = 128usize;
    let mut pixels = vec![0u32; size * size];
    let hash = label
        .bytes()
        .fold(0x811c_9dc5u32, |acc, b| acc.wrapping_mul(16_777_619) ^ b as u32);
    let palette: [(u8, u8, u8); 5] = [
        (56, 130, 246),
        (99, 102, 241),
        (16, 185, 129),
        (245, 158, 11),
        (236, 72, 153),
    ];
    let (br, bg, bb) = palette[(hash as usize) % palette.len()];

    let pad = 12.0f32;
    let half = (size as f32 - pad * 2.0) * 0.5;
    let rad = 28.0f32;
    let cx = size as f32 * 0.5;
    let cy = size as f32 * 0.5;

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let dx = (px - cx).abs() - (half - rad);
            let dy = (py - cy).abs() - (half - rad);
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - rad;
            let cov = (0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.01 {
                let shade = 1.08 - (py / size as f32) * 0.22;
                let r = (br as f32 * shade).clamp(0.0, 255.0) as u8;
                let g = (bg as f32 * shade).clamp(0.0, 255.0) as u8;
                let b = (bb as f32 * shade).clamp(0.0, 255.0) as u8;
                let a = (cov * 245.0).round() as u32;
                pixels[y * size + x] = (a << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
            }
        }
    }

    // Minimal crisp centered glyph dot/ring indicator for Settings/unknown apps
    let ch = label.chars().next().unwrap_or('A').to_ascii_uppercase();
    let is_settings = label.to_ascii_lowercase().contains("setting");
    for y in 40..88 {
        for x in 40..88 {
            let dx = (x as f32 + 0.5) - cx;
            let dy = (y as f32 + 0.5) - cy;
            let dist = dx.hypot(dy);
            let on = if is_settings {
                (dist - 16.0).abs() <= 4.4 || dist <= 5.2
            } else {
                // Clean geometric initial-inspired center emblem
                let bar = dy.abs() <= 4.4 && dx.abs() <= 14.0;
                let stem = dx.abs() <= 4.4 && dy.abs() <= 17.0;
                if matches!(ch, 'H' | 'T' | 'E' | 'F' | 'L') {
                    bar || stem
                } else {
                    (dist - 15.0).abs() <= 4.4
                }
            };
            if on {
                pixels[y * size + x] = 0xFF_FFFFFF;
            }
        }
    }

    CachedDockIcon {
        width: size,
        height: size,
        pixels,
        mip64_pixels: Vec::new(),
        rest_size: 0,
        rest_pixels: Vec::new(),
    }
}

/// Exact box/area-averaged downsampler for premultiplied ARGB icons (eliminates jagged diagonal edges).
pub fn resample_icon_premul_area(
    src: &[u32],
    sw: usize,
    sh: usize,
    dw: usize,
    dh: usize,
) -> Vec<u32> {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw * sh {
        return Vec::new();
    }
    if sw == dw && sh == dh {
        return src[..sw * sh].to_vec();
    }
    if sw <= dw && sh <= dh {
        return resample_icon_premul_bilinear(src, sw, sh, dw, dh);
    }

    let mut dst = vec![0u32; dw * dh];
    let scale_x = sw as f32 / dw as f32;
    let scale_y = sh as f32 / dh as f32;

    for dy in 0..dh {
        let sy0f = dy as f32 * scale_y;
        let sy1f = (dy + 1) as f32 * scale_y;
        let iy0 = (sy0f.floor() as usize).min(sh - 1);
        let iy1 = ((sy1f.ceil() as usize).saturating_sub(1)).min(sh - 1);

        for dx in 0..dw {
            let sx0f = dx as f32 * scale_x;
            let sx1f = (dx + 1) as f32 * scale_x;
            let ix0 = (sx0f.floor() as usize).min(sw - 1);
            let ix1 = ((sx1f.ceil() as usize).saturating_sub(1)).min(sw - 1);

            let mut sum_a = 0.0f32;
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_w = 0.0f32;

            for sy in iy0..=iy1 {
                let wy = (sy1f.min((sy + 1) as f32) - sy0f.max(sy as f32)).max(0.0);
                if wy <= 0.0 {
                    continue;
                }
                let row = sy * sw;
                for sx in ix0..=ix1 {
                    let wx = (sx1f.min((sx + 1) as f32) - sx0f.max(sx as f32)).max(0.0);
                    let w = wx * wy;
                    if w <= 0.0 {
                        continue;
                    }
                    sum_w += w;
                    let c = src[row + sx];
                    if c != 0 {
                        sum_a += (c >> 24) as f32 * w;
                        sum_r += ((c >> 16) & 0xFF) as f32 * w;
                        sum_g += ((c >> 8) & 0xFF) as f32 * w;
                        sum_b += (c & 0xFF) as f32 * w;
                    }
                }
            }

            if sum_w > 0.0 {
                let inv = 1.0 / sum_w;
                let a = (sum_a * inv).round().clamp(0.0, 255.0) as u32;
                if a == 0 {
                    continue;
                }
                let r = ((sum_r * inv).round().clamp(0.0, 255.0) as u32).min(a);
                let g = ((sum_g * inv).round().clamp(0.0, 255.0) as u32).min(a);
                let b = ((sum_b * inv).round().clamp(0.0, 255.0) as u32).min(a);
                dst[dy * dw + dx] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }
    dst
}

pub fn resample_icon_premul_bilinear(
    src: &[u32],
    sw: usize,
    sh: usize,
    dw: usize,
    dh: usize,
) -> Vec<u32> {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw * sh {
        return Vec::new();
    }
    if sw == dw && sh == dh {
        return src[..sw * sh].to_vec();
    }
    let mut dst = vec![0u32; dw * dh];
    let max_sx = (sw - 1) as f32;
    let max_sy = (sh - 1) as f32;

    for dy in 0..dh {
        let sy = (((dy as f32 + 0.5) / dh as f32) * sh as f32 - 0.5).clamp(0.0, max_sy);
        let sy0 = sy.floor() as usize;
        let sy1 = (sy0 + 1).min(sh - 1);
        let fy_q8 = ((sy - sy0 as f32) * 256.0).round() as u32;
        let inv_fy = 256 - fy_q8;
        let row0 = sy0 * sw;
        let row1 = sy1 * sw;

        for dx in 0..dw {
            let sx = (((dx as f32 + 0.5) / dw as f32) * sw as f32 - 0.5).clamp(0.0, max_sx);
            let sx0 = sx.floor() as usize;
            let sx1 = (sx0 + 1).min(sw - 1);
            let fx_q8 = ((sx - sx0 as f32) * 256.0).round() as u32;
            let inv_fx = 256 - fx_q8;

            let c00 = src[row0 + sx0];
            let c10 = src[row0 + sx1];
            let c01 = src[row1 + sx0];
            let c11 = src[row1 + sx1];
            if (c00 | c10 | c01 | c11) == 0 {
                continue;
            }

            let w00 = (inv_fx * inv_fy + 128) >> 8;
            let w10 = (fx_q8 * inv_fy + 128) >> 8;
            let w01 = (inv_fx * fy_q8 + 128) >> 8;
            let w11 = (fx_q8 * fy_q8 + 128) >> 8;

            let a = (((c00 >> 24) * w00
                + (c10 >> 24) * w10
                + (c01 >> 24) * w01
                + (c11 >> 24) * w11
                + 128)
                >> 8)
                .min(255);
            if a == 0 {
                continue;
            }
            let r = ((((c00 >> 16) & 0xFF) * w00
                + ((c10 >> 16) & 0xFF) * w10
                + ((c01 >> 16) & 0xFF) * w01
                + ((c11 >> 16) & 0xFF) * w11
                + 128)
                >> 8)
                .min(a);
            let g = ((((c00 >> 8) & 0xFF) * w00
                + ((c10 >> 8) & 0xFF) * w10
                + ((c01 >> 8) & 0xFF) * w01
                + ((c11 >> 8) & 0xFF) * w11
                + 128)
                >> 8)
                .min(a);
            let b = (((c00 & 0xFF) * w00
                + (c10 & 0xFF) * w10
                + (c01 & 0xFF) * w01
                + (c11 & 0xFF) * w11
                + 128)
                >> 8)
                .min(a);
            dst[dy * dw + dx] = (a << 24) | (r << 16) | (g << 8) | b;
        }
    }
    dst
}

// =========================================================================
// Helpers: Process Path, Env Expansion, Strings, and Depth-Aware JSON Scanner
// =========================================================================

fn query_process_identity(pid: u32) -> (Option<String>, String) {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (None, String::new());
        };
        let mut buf = vec![0u16; 520];
        let mut len = buf.len() as u32;
        let exe_path = if QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
            && len > 0
        {
            Some(sanitize_single_line(&String::from_utf16_lossy(
                &buf[..len as usize],
            )))
        } else {
            None
        };

        let mut aumid_buf = [0u16; 260];
        let mut aumid_len = aumid_buf.len() as u32;
        let aumid_rc = GetApplicationUserModelId(handle, &mut aumid_len, aumid_buf.as_mut_ptr());
        let proc_aumid = if aumid_rc == 0 && aumid_len > 1 {
            let slice_end = (aumid_len as usize - 1).min(aumid_buf.len());
            sanitize_single_line(&from_wide_null(&aumid_buf[..slice_end]))
        } else {
            String::new()
        };

        let _ = CloseHandle(handle);
        (exe_path, proc_aumid)
    }
}

fn friendly_name_from_exe(exe_path: &str, title: &str) -> String {
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match stem.as_str() {
        "msedge" => "Microsoft Edge".to_string(),
        "chrome" => "Google Chrome".to_string(),
        "firefox" => "Firefox".to_string(),
        "explorer" => "File Explorer".to_string(),
        "windowsterminal" | "wt" => "Terminal".to_string(),
        "code" => "VS Code".to_string(),
        "systemsettings" => "Settings".to_string(),
        "notepad" => "Notepad".to_string(),
        "spotify" => "Spotify".to_string(),
        "discord" => "Discord".to_string(),
        _ if !stem.is_empty() && stem != "applicationframehost" => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                None => title.to_string(),
            }
        }
        _ => title.split(" - ").last().unwrap_or(title).to_string(),
    }
}

fn normalize_exe_key(path: &str) -> String {
    sanitize_single_line(path)
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn file_stem_lower(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let var: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                if let Ok(val) = std::env::var(&var) {
                    out.push_str(&val);
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    sanitize_single_line(&out)
}

fn sanitize_single_line(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\r' && c != '\n' && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn from_wide_null(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            other => out.push(other),
        }
    }
    out
}

fn unescape_json_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Finds a key specifically at object depth 1 inside a JSON object string (ignoring nested keys).
fn find_depth1_key_value_start(json: &str, key: &str) -> Option<usize> {
    let bytes = json.as_bytes();
    let mut depth_brace = 0usize;
    let mut depth_bracket = 0usize;
    let mut in_str = false;
    let mut esc = false;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => {
                let str_start = i + 1;
                i += 1;
                let mut k_esc = false;
                while i < bytes.len() {
                    let kb = bytes[i];
                    if k_esc {
                        k_esc = false;
                    } else if kb == b'\\' {
                        k_esc = true;
                    } else if kb == b'"' {
                        break;
                    }
                    i += 1;
                }
                let str_end = i;
                if depth_brace == 1 && depth_bracket == 0 && &json[str_start..str_end] == key {
                    let mut j = str_end + 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b':' {
                        j += 1;
                        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        return Some(j);
                    }
                }
            }
            b'{' => depth_brace += 1,
            b'}' => depth_brace = depth_brace.saturating_sub(1),
            b'[' => depth_bracket += 1,
            b']' => depth_bracket = depth_bracket.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    None
}

fn extract_top_level_bool(json: &str, key: &str) -> Option<bool> {
    let start = find_depth1_key_value_start(json, key)?;
    let rest = &json[start..];
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn extract_top_level_i32(json: &str, key: &str) -> Option<i32> {
    let start = find_depth1_key_value_start(json, key)?;
    let rest = &json[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn extract_top_level_array_objects(json: &str, key: &str) -> Vec<String> {
    let Some(start) = find_depth1_key_value_start(json, key) else {
        return Vec::new();
    };
    let bytes = json.as_bytes();
    if start >= bytes.len() || bytes[start] != b'[' {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut i = start + 1;
    let mut in_str = false;
    let mut esc = false;
    let mut obj_depth = 0usize;
    let mut obj_start = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if obj_depth == 0 {
                    obj_start = i;
                }
                obj_depth += 1;
            }
            b'}' => {
                if obj_depth > 0 {
                    obj_depth -= 1;
                    if obj_depth == 0 {
                        out.push(json[obj_start..=i].to_string());
                    }
                }
            }
            b']' if obj_depth == 0 => break,
            _ => {}
        }
        i += 1;
    }
    out
}

fn extract_object_string(obj: &str, key: &str) -> Option<String> {
    let start = find_depth1_key_value_start(obj, key)?;
    let bytes = obj.as_bytes();
    if start >= bytes.len() || bytes[start] != b'"' {
        return None;
    }
    let mut i = start + 1;
    let mut esc = false;
    while i < bytes.len() {
        let b = bytes[i];
        if esc {
            esc = false;
        } else if b == b'\\' {
            esc = true;
        } else if b == b'"' {
            return Some(unescape_json_str(&obj[start + 1..i]));
        }
        i += 1;
    }
    None
}

fn extract_object_i32(obj: &str, key: &str) -> Option<i32> {
    extract_top_level_i32(obj, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dock_config_roundtrip() {
        let test_path = std::env::temp_dir().join("test_notdynamicisland_dock_cfg.json");
        let _ = fs::remove_file(&test_path);

        let mut cfg = DockConfig::default();
        assert!(cfg.show_in_screenshots);
        assert!(cfg.show_system_tray);
        assert!(!cfg.tray_use_24h);
        cfg.config_path = test_path.clone();
        cfg.enabled = true;
        cfg.show_system_tray = false;
        cfg.tray_use_24h = true;
        cfg.smart_autohide = false;
        cfg.magnification = true;
        cfg.show_in_screenshots = false;
        cfg.icon_size_px = 46;
        cfg.pinned_apps.push(PinnedDockApp {
            name: "MyBrowser".to_string(),
            target_path: "AppRoot\\MyBrowser\\browser.exe".to_string(),
            resolved_exe: "approot\\mybrowser\\browser.exe".to_string(),
            args: "--profile \"Work\"".to_string(),
            icon_path: "AppRoot\\MyBrowser\\browser.ico".to_string(),
            icon_index: -2,
        });
        cfg.save();

        let loaded = DockConfig::load_from_path(test_path.clone());
        assert!(loaded.enabled);
        assert!(!loaded.show_system_tray);
        assert!(loaded.tray_use_24h);
        assert_eq!(loaded.schema_version, CURRENT_DOCK_SCHEMA_VERSION);
        assert!(!loaded.smart_autohide);
        assert!(loaded.magnification);
        assert!(!loaded.show_in_screenshots);
        assert_eq!(loaded.icon_size_px, 46);
        assert_eq!(loaded.pinned_apps.len(), 1);
        assert_eq!(loaded.pinned_apps[0].name, "MyBrowser");
        assert_eq!(loaded.pinned_apps[0].args, "--profile \"Work\"");
        assert_eq!(loaded.pinned_apps[0].icon_index, -2);

        // Verify explicit `true` serialization as well, and backward-compatible defaults when omitted
        let mut cfg_true = loaded;
        cfg_true.show_in_screenshots = true;
        cfg_true.show_system_tray = true;
        cfg_true.save();
        let reloaded_true = DockConfig::load_from_path(test_path.clone());
        assert!(reloaded_true.show_in_screenshots);
        assert!(reloaded_true.show_system_tray);

        let legacy_json = "{\"schema_version\":2,\"enabled\":true,\"pinned_apps\":[]}";
        let parsed_legacy = DockConfig::parse_json(legacy_json);
        assert!(parsed_legacy.show_in_screenshots);
        assert!(parsed_legacy.show_system_tray);
        assert!(!parsed_legacy.tray_use_24h);

        let _ = fs::remove_file(&test_path);
    }

    #[test]
    fn test_parse_taskband_favorites_pidls() {
        let mut blob = Vec::new();
        // Item 0: tag 0x00, len 6, dummy PIDL
        blob.push(0x00);
        blob.extend_from_slice(&6u32.to_le_bytes());
        blob.extend_from_slice(&[0x04, 0x00, 0x1F, 0x80, 0x00, 0x00]);
        // Item 1: tag 0x00, len 8, dummy PIDL
        blob.push(0x00);
        blob.extend_from_slice(&8u32.to_le_bytes());
        blob.extend_from_slice(&[0x06, 0x00, 0x20, 0x01, 0x02, 0x03, 0x00, 0x00]);
        // Sentinel terminator
        blob.push(0xFF);
        // Trailing bytes after 0xFF must be ignored
        blob.extend_from_slice(&[0x00, 0x04, 0x00, 0x00, 0x00, 1, 2, 3, 4]);

        let parsed = parse_taskband_favorites_pidls(&blob);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].len(), 6);
        assert_eq!(parsed[1].len(), 8);

        // Truncated safety check
        let broken = [0x00, 0x20, 0x00, 0x00, 0x00, 0xAA, 0xBB];
        assert!(parse_taskband_favorites_pidls(&broken).is_empty());
    }

    #[test]
    fn test_dock_merge_dedup_and_active_dots() {
        let pinned = vec![
            PinnedDockApp {
                name: "MyBrowser".to_string(),
                target_path: "Apps\\MyBrowser\\browser.exe".to_string(),
                resolved_exe: "apps\\mybrowser\\browser.exe".to_string(),
                args: String::new(),
                icon_path: String::new(),
                icon_index: 0,
            },
            PinnedDockApp {
                name: "TextPad".to_string(),
                target_path: "Apps\\TextPad\\textpad.exe".to_string(),
                resolved_exe: "apps\\textpad\\textpad.exe".to_string(),
                args: String::new(),
                icon_path: String::new(),
                icon_index: 0,
            },
        ];

        let running = vec![
            RunningAppGroup {
                exe_key: "apps\\mybrowser\\browser.exe".to_string(),
                title: "MyBrowser - Tab".to_string(),
                exe_path: "Apps\\MyBrowser\\browser.exe".to_string(),
                hwnds: vec![101, 102],
                windows: vec![
                    DockWindowEntry {
                        hwnd: 101,
                        title: "MyBrowser - Tab 1".to_string(),
                        is_active: true,
                        is_minimized: false,
                    },
                    DockWindowEntry {
                        hwnd: 102,
                        title: "MyBrowser - Tab 2".to_string(),
                        is_active: false,
                        is_minimized: false,
                    },
                ],
                is_active: true,
                aumid: "MyBrowser".to_string(),
                is_pwa: false,
                has_pkg_aumid: false,
            },
            RunningAppGroup {
                exe_key: "apps\\term\\termapp.exe".to_string(),
                title: "TermApp Shell".to_string(),
                exe_path: "Apps\\Term\\termapp.exe".to_string(),
                hwnds: vec![205],
                windows: vec![DockWindowEntry {
                    hwnd: 205,
                    title: "TermApp Shell".to_string(),
                    is_active: false,
                    is_minimized: false,
                }],
                is_active: false,
                aumid: String::new(),
                is_pwa: false,
                has_pkg_aumid: false,
            },
        ];

        let items = merge_pinned_and_running(&pinned, &running);
        // Should have 3 items (MyBrowser deduped + TextPad + unpinned TermApp), NOT 4!
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].kind, DockItemKind::Pinned);
        assert_eq!(items[0].hwnds, vec![101, 102]);
        assert_eq!(items[0].windows.len(), 2);
        assert!(items[0].is_focused);

        assert_eq!(items[1].kind, DockItemKind::Pinned);
        assert!(items[1].hwnds.is_empty());
        assert!(!items[1].is_focused);

        assert_eq!(items[2].kind, DockItemKind::Running);
        assert_eq!(items[2].hwnds, vec![205]);
        assert!(!items[2].is_focused);
    }

    #[test]
    fn test_youtube_browser_tab_does_not_match_youtube_pwa_pin() {
        let pinned = vec![
            PinnedDockApp {
                name: "Brave".to_string(),
                target_path: "Apps\\Brave\\brave.exe".to_string(),
                resolved_exe: "apps\\brave\\brave.exe".to_string(),
                args: String::new(),
                icon_path: String::new(),
                icon_index: 0,
            },
            PinnedDockApp {
                name: "YouTube".to_string(),
                target_path: "Apps\\Brave\\brave_proxy.exe".to_string(),
                resolved_exe: "apps\\brave\\brave_proxy.exe".to_string(),
                args: "--profile-directory=Default --app-id=agimnkijcaahngcdmfeangaknmldooml".to_string(),
                icon_path: String::new(),
                icon_index: 0,
            },
            PinnedDockApp {
                name: "VideoApp".to_string(),
                target_path: "shell:AppsFolder\\SampleVendor.VideoApp_12345!App".to_string(),
                resolved_exe: String::new(),
                args: String::new(),
                icon_path: String::new(),
                icon_index: 0,
            },
        ];

        // Case A: Regular Brave window playing YouTube (NOT a PWA)
        let regular_tab_only = vec![RunningAppGroup {
            exe_key: "apps\\brave\\brave.exe".to_string(),
            title: "Music Mix - YouTube - Brave".to_string(),
            exe_path: "Apps\\Brave\\brave.exe".to_string(),
            hwnds: vec![501],
            windows: vec![DockWindowEntry {
                hwnd: 501,
                title: "Music Mix - YouTube - Brave".to_string(),
                is_active: true,
                is_minimized: false,
            }],
            is_active: true,
            aumid: "Brave.UserData.Profile1".to_string(),
            is_pwa: false,
            has_pkg_aumid: false,
        }];

        let items_a = merge_pinned_and_running(&pinned, &regular_tab_only);
        assert_eq!(items_a[0].label, "Brave");
        assert_eq!(items_a[0].hwnds, vec![501]);
        assert!(items_a[0].is_focused);
        assert_eq!(items_a[1].label, "YouTube");
        assert!(items_a[1].hwnds.is_empty());
        assert!(!items_a[1].is_focused);
        assert!(items_a[2].hwnds.is_empty());

        // Case B: Regular Brave YouTube tab + Real standalone YouTube PWA (_crx_)
        let with_pwa = vec![
            regular_tab_only[0].clone(),
            RunningAppGroup {
                exe_key: "apps\\brave\\brave.exe".to_string(),
                title: "YouTube".to_string(),
                exe_path: "Apps\\Brave\\brave.exe".to_string(),
                hwnds: vec![777],
                windows: vec![DockWindowEntry {
                    hwnd: 777,
                    title: "YouTube".to_string(),
                    is_active: false,
                    is_minimized: false,
                }],
                is_active: false,
                aumid: "Brave._crx_agimnkijcaahngcdmfeangaknmldooml".to_string(),
                is_pwa: true,
                has_pkg_aumid: false,
            },
        ];
        let items_b = merge_pinned_and_running(&pinned, &with_pwa);
        assert_eq!(items_b[0].hwnds, vec![501]);
        assert_eq!(items_b[1].hwnds, vec![777]);
    }

    #[test]
    fn test_multi_profile_browser_groups_windows_with_titles() {
        let pinned = vec![PinnedDockApp {
            name: "Brave".to_string(),
            target_path: "Apps\\Brave\\brave.exe".to_string(),
            resolved_exe: "apps\\brave\\brave.exe".to_string(),
            args: String::new(),
            icon_path: String::new(),
            icon_index: 0,
        }];
        let running = vec![
            RunningAppGroup {
                exe_key: "apps\\brave\\brave.exe".to_string(),
                title: "Docs - Profile B - Brave".to_string(),
                exe_path: "Apps\\Brave\\brave.exe".to_string(),
                hwnds: vec![201],
                windows: vec![DockWindowEntry {
                    hwnd: 201,
                    title: "Docs - Profile B - Brave".to_string(),
                    is_active: false,
                    is_minimized: false,
                }],
                is_active: false,
                aumid: "Brave.UserData.Profile2".to_string(),
                is_pwa: false,
                has_pkg_aumid: false,
            },
            RunningAppGroup {
                exe_key: "apps\\brave\\brave.exe".to_string(),
                title: "Mail - Profile A - Brave".to_string(),
                exe_path: "Apps\\Brave\\brave.exe".to_string(),
                hwnds: vec![101],
                windows: vec![DockWindowEntry {
                    hwnd: 101,
                    title: "Mail - Profile A - Brave".to_string(),
                    is_active: true,
                    is_minimized: false,
                }],
                is_active: true,
                aumid: "Brave.UserData.Profile1".to_string(),
                is_pwa: false,
                has_pkg_aumid: false,
            },
        ];

        let items = merge_pinned_and_running(&pinned, &running);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].windows.len(), 2);
        // Active profile window should be sorted first cleanly
        assert_eq!(items[0].windows[0].hwnd, 101);
        assert_eq!(items[0].windows[0].title, "Mail - Profile A - Brave");
        assert_eq!(items[0].windows[1].hwnd, 201);
        assert_eq!(items[0].windows[1].title, "Docs - Profile B - Brave");
    }

    #[test]
    fn test_unpinned_multi_profile_browser_groups_together() {
        let running = vec![
            RunningAppGroup {
                exe_key: "apps\\browser\\browser.exe".to_string(),
                title: "Tab 1 - Profile 1".to_string(),
                exe_path: "Apps\\Browser\\browser.exe".to_string(),
                hwnds: vec![301],
                windows: vec![DockWindowEntry {
                    hwnd: 301,
                    title: "Tab 1 - Profile 1".to_string(),
                    is_active: false,
                    is_minimized: false,
                }],
                is_active: false,
                aumid: "Browser.UserData.Profile1".to_string(),
                is_pwa: false,
                has_pkg_aumid: false,
            },
            RunningAppGroup {
                exe_key: "apps\\browser\\browser.exe".to_string(),
                title: "Tab 2 - Profile 2".to_string(),
                exe_path: "Apps\\Browser\\browser.exe".to_string(),
                hwnds: vec![302],
                windows: vec![DockWindowEntry {
                    hwnd: 302,
                    title: "Tab 2 - Profile 2".to_string(),
                    is_active: true,
                    is_minimized: false,
                }],
                is_active: true,
                aumid: "Browser.UserData.Profile2".to_string(),
                is_pwa: false,
                has_pkg_aumid: false,
            },
        ];

        let items = merge_pinned_and_running(&[], &running);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, DockItemKind::Running);
        assert_eq!(items[0].windows.len(), 2);
        assert_eq!(items[0].windows[0].hwnd, 302);
        assert_eq!(items[0].windows[1].hwnd, 301);
        assert!(items[0].is_focused);
    }

    #[test]
    fn test_area_downscaler_smooths_diagonal_edges() {
        // Synthetic 256x256 diagonal white wedge in premultiplied ARGB
        let mut src = vec![0u32; 256 * 256];
        for y in 0..256 {
            for x in 0..256 {
                if x >= y && x - y <= 36 {
                    src[y * 256 + x] = 0xFFFF_8040;
                }
            }
        }
        for target in [64usize, 42usize] {
            let out = resample_icon_premul_area(&src, 256, 256, target, target);
            assert_eq!(out.len(), target * target);
            let mut has_partial_alpha = false;
            for &px in &out {
                let a = px >> 24;
                let r = (px >> 16) & 0xFF;
                let g = (px >> 8) & 0xFF;
                let b = px & 0xFF;
                assert!(r <= a && g <= a && b <= a);
                if a > 0 && a < 255 {
                    has_partial_alpha = true;
                }
            }
            assert!(has_partial_alpha, "Expected smooth anti-aliased edge pixels for {target}x{target}");
        }
    }

    #[test]
    fn test_compute_overflow_popup_pos() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        // Centered above chevron anchor
        let (x, y) = compute_overflow_popup_pos(1660, 1020, 180, 90, mon);
        assert_eq!(x, 1570);
        assert_eq!(y, 922);

        // Right-edge clamping inside monitor bounds
        let (x_right, _) = compute_overflow_popup_pos(1905, 1020, 200, 90, mon);
        assert_eq!(x_right, 1712);

        // Left-edge clamping inside monitor bounds
        let (x_left, y_top) = compute_overflow_popup_pos(20, 40, 180, 90, mon);
        assert_eq!(x_left, 8);
        assert_eq!(y_top, 8);
    }

    #[test]
    fn test_scale_overflow_dims_for_dpi() {
        assert_eq!(scale_overflow_dims_for_dpi(160, 80, 96, 96), (160, 80));
        assert_eq!(scale_overflow_dims_for_dpi(160, 80, 96, 120), (200, 100));
        assert_eq!(scale_overflow_dims_for_dpi(160, 80, 96, 144), (240, 120));
        assert_eq!(scale_overflow_dims_for_dpi(240, 120, 144, 96), (160, 80));
    }

    #[test]
    fn test_parse_watchdog_args_from() {
        assert_eq!(
            parse_watchdog_args_from(["--taskbar-watchdog", "12345", "1"]),
            Some((12345, true))
        );
        assert_eq!(
            parse_watchdog_args_from(["--taskbar-watchdog", "42", "0"]),
            Some((42, false))
        );
        assert_eq!(
            parse_watchdog_args_from(["--taskbar-watchdog", "not_a_pid", "1"]),
            None
        );
        assert_eq!(
            parse_watchdog_args_from(["--taskbar-watchdog", "12345"]),
            None
        );
        assert_eq!(parse_watchdog_args_from(["--other", "12345", "1"]), None);
    }

    #[test]
    fn test_is_tray_chevron_uia_element() {
        let names = vec![
            "show hidden icons".to_string(),
            "notification chevron".to_string(),
            "tampilkan ikon tersembunyi".to_string(),
            "versteckte symbole einblenden".to_string(),
        ];
        assert!(is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "Show Hidden Icons",
            &names
        ));
        assert!(is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "Show Hidden Icons Hide",
            &names
        ));
        assert!(is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "Show Hidden Icons Show hidden icons",
            &names
        ));
        assert!(is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "  Tampilkan ikon tersembunyi  ",
            &names
        ));
        assert!(is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "Versteckte Symbole einblenden",
            &names
        ));
        assert!(is_tray_chevron_uia_element(
            "",
            "SystemTray.ChevronIconView",
            "",
            &names
        ));
        assert!(is_tray_chevron_uia_element(
            "NotificationChevron",
            "Button",
            "",
            &names
        ));

        // Non-chevron tray icons must never match
        assert!(!is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "Touch Keyboard",
            &names
        ));
        assert!(!is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.AccentButton",
            "Network ExampleWiFi\nInternet access",
            &names
        ));
        assert!(!is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.OmniButtonCenter",
            "Volume Speakers: 50%",
            &names
        ));
        assert!(!is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.AccentButton",
            "Power Battery status: 80% remaining",
            &names
        ));
        assert!(!is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.OmniButtonLeft",
            "Clock 12:00 PM\n1/1/2026",
            &names
        ));
        assert!(!is_tray_chevron_uia_element(
            "SystemTrayIcon",
            "SystemTray.ShowDesktopButton",
            "Show Desktop",
            &names
        ));
    }

    #[test]
    fn test_is_touch_keyboard_uia_element() {
        let names = vec!["touch keyboard".to_string(), "keyboard sentuh".to_string()];
        assert!(is_touch_keyboard_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "Touch Keyboard",
            &names
        ));
        assert!(is_touch_keyboard_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "  Keyboard Sentuh  ",
            &names
        ));
        assert!(is_touch_keyboard_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "Touch Keyboard Show",
            &names
        ));

        // Chevron and unrelated tray icons must never match
        assert!(!is_touch_keyboard_uia_element(
            "SystemTrayIcon",
            "SystemTray.NormalButton",
            "Show Hidden Icons Hide",
            &names
        ));
        assert!(!is_touch_keyboard_uia_element(
            "NotificationChevron",
            "Button",
            "Touch Keyboard",
            &names
        ));
        assert!(!is_touch_keyboard_uia_element(
            "",
            "SystemTray.ChevronIconView",
            "Touch Keyboard",
            &names
        ));
        assert!(!is_touch_keyboard_uia_element(
            "SystemTrayIcon",
            "SystemTray.AccentButton",
            "Network ExampleWiFi\nInternet access",
            &names
        ));
        assert!(!is_touch_keyboard_uia_element(
            "SystemTrayIcon",
            "SystemTray.OmniButtonCenter",
            "Volume Speakers: 50%",
            &names
        ));
        assert!(!is_touch_keyboard_uia_element(
            "SystemTrayIcon",
            "SystemTray.OmniButtonLeft",
            "Clock 12:00 PM\n1/1/2026",
            &names
        ));
    }

    #[test]
    fn test_is_window_obstructing_dock() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let trigger_y = 1080 - 64;

        // Maximized window reaching bottom trigger band
        assert!(is_window_obstructing_dock(
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            },
            mon,
            trigger_y,
            true
        ));
        // Borderless fullscreen
        assert!(is_window_obstructing_dock(mon, mon, trigger_y, false));
        // Wide window covering bottom band without IsZoomed
        assert!(is_window_obstructing_dock(
            RECT {
                left: 40,
                top: 80,
                right: 1880,
                bottom: 1030,
            },
            mon,
            trigger_y,
            false
        ));
        // Small centered windowed app
        assert!(!is_window_obstructing_dock(
            RECT {
                left: 300,
                top: 150,
                right: 1400,
                bottom: 900,
            },
            mon,
            trigger_y,
            false
        ));
        // Fullscreen window on a different monitor
        assert!(!is_window_obstructing_dock(
            RECT {
                left: 1920,
                top: 0,
                right: 3840,
                bottom: 1080,
            },
            mon,
            trigger_y,
            true
        ));
    }

    #[test]
    fn test_is_shell_framed_small_icon_and_crop() {
        let size = 256usize;
        // 1. Explorer-framed 48x48 icon: 2px outer dark frame + 1px inner light rim + moat + 48x48 center
        let mut framed = vec![0u32; size * size];
        for y in 0..size {
            for x in 0..size {
                let d_edge = x.min(y).min(size - 1 - x).min(size - 1 - y);
                if d_edge <= 1 {
                    framed[y * size + x] = 0x2600_0000;
                } else if d_edge == 2 {
                    framed[y * size + x] = 0x4DFF_FFFF;
                } else if (104..152).contains(&x) && (104..152).contains(&y) {
                    framed[y * size + x] = 0xFF10_C080;
                }
            }
        }
        assert!(is_shell_framed_small_icon(&framed, size, size));
        let cropped = crop_inner_icon_square(&framed, size, size).expect("expected cropped icon");
        assert_eq!(cropped.width, cropped.height);
        assert!(cropped.width >= 52 && cropped.width <= 60);
        // Outer border of cropped result must be transparent (frame stripped)
        assert_eq!(cropped.pixels[0] >> 24, 0);
        assert_eq!(
            cropped.pixels[(cropped.height / 2) * cropped.width + (cropped.width / 2)],
            0xFF10_C080
        );

        // 2. Unbordered tiny icon (40x40 in top-left corner)
        let mut tiny = vec![0u32; size * size];
        for y in 0..40 {
            for x in 0..40 {
                tiny[y * size + x] = 0xFF33_66FF;
            }
        }
        assert!(is_shell_framed_small_icon(&tiny, size, size));

        // 3. Normal rounded tile (220x220 centered)
        let mut normal = vec![0u32; size * size];
        for y in 18..238 {
            for x in 18..238 {
                normal[y * size + x] = 0xFFFF_AA00;
            }
        }
        assert!(!is_shell_framed_small_icon(&normal, size, size));

        // 4. Full-bleed square tile (256x256)
        let full = vec![0xFF25_D366u32; size * size];
        assert!(!is_shell_framed_small_icon(&full, size, size));

        // 5. Clean 48x48 icon
        let clean48 = vec![0xFF11_2233u32; 48 * 48];
        assert!(!is_shell_framed_small_icon(&clean48, 48, 48));
    }

    #[test]
    fn test_file_explorer_lnk_pin_matches_running_explorer() {
        let pinned = vec![PinnedDockApp {
            name: "File Explorer".to_string(),
            target_path: "Pins\\File Explorer.lnk".to_string(),
            resolved_exe: String::new(),
            args: String::new(),
            icon_path: "SysRoot\\explorer.exe".to_string(),
            icon_index: 0,
        }];
        let running = vec![RunningAppGroup {
            exe_key: "sysroot\\explorer.exe".to_string(),
            title: "Downloads".to_string(),
            exe_path: "SysRoot\\Explorer.EXE".to_string(),
            hwnds: vec![404],
            windows: vec![DockWindowEntry {
                hwnd: 404,
                title: "Downloads".to_string(),
                is_active: true,
                is_minimized: false,
            }],
            is_active: true,
            aumid: String::new(),
            is_pwa: false,
            has_pkg_aumid: false,
        }];

        let items = merge_pinned_and_running(&pinned, &running);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, DockItemKind::Pinned);
        assert_eq!(items[0].hwnds, vec![404]);
        assert!(items[0].is_focused);
    }

    #[test]
    fn test_packaged_app_uses_appsfolder_icon_and_matches_pin() {
        let running = vec![RunningAppGroup {
            exe_key: "programfiles\\windowsapps\\samplevendor.photoviewer_1.0\\viewer.exe"
                .to_string(),
            title: "vacation.png".to_string(),
            exe_path: "ProgramFiles\\WindowsApps\\SampleVendor.PhotoViewer_1.0\\Viewer.exe"
                .to_string(),
            hwnds: vec![512],
            windows: vec![DockWindowEntry {
                hwnd: 512,
                title: "vacation.png".to_string(),
                is_active: false,
                is_minimized: false,
            }],
            is_active: false,
            aumid: "SampleVendor.PhotoViewer_12345!App".to_string(),
            is_pwa: false,
            has_pkg_aumid: true,
        }];

        // Unpinned: resolves icon_path to shell:AppsFolder\<AUMID>
        let unpinned_items = merge_pinned_and_running(&[], &running);
        assert_eq!(unpinned_items.len(), 1);
        assert_eq!(
            unpinned_items[0].icon_path,
            "shell:AppsFolder\\SampleVendor.PhotoViewer_12345!App"
        );
        assert_eq!(
            unpinned_items[0].icon_key,
            "run:appx:samplevendor.photoviewer_12345!app"
        );

        // Pinned: matches running window by exact AUMID even when title is a filename
        let pinned = vec![PinnedDockApp {
            name: "Photo Viewer".to_string(),
            target_path: "shell:AppsFolder\\SampleVendor.PhotoViewer_12345!App".to_string(),
            resolved_exe: String::new(),
            args: String::new(),
            icon_path: "shell:AppsFolder\\SampleVendor.PhotoViewer_12345!App".to_string(),
            icon_index: 0,
        }];
        let pinned_items = merge_pinned_and_running(&pinned, &running);
        assert_eq!(pinned_items.len(), 1);
        assert_eq!(pinned_items[0].kind, DockItemKind::Pinned);
        assert_eq!(pinned_items[0].hwnds, vec![512]);
    }

    #[test]
    fn test_edge_msix_webapp_detected_as_pwa_and_matches_pin() {
        assert!(is_pwa_window(
            "www.example.com-1234abcd_xyz!App",
            "msedge",
            "Example Video"
        ));
        assert!(!is_pwa_window(
            "MSEdge.UserData.Profile1",
            "msedge",
            "Example Video"
        ));
        assert!(!is_pwa_window(
            "www.example.com-1234abcd_xyz!App",
            "msedge",
            "Example - Microsoft Edge"
        ));

        let running = vec![RunningAppGroup {
            exe_key: "programfiles\\browser\\msedge.exe".to_string(),
            title: "Example Video".to_string(),
            exe_path: "ProgramFiles\\Browser\\msedge.exe".to_string(),
            hwnds: vec![618],
            windows: vec![DockWindowEntry {
                hwnd: 618,
                title: "Example Video".to_string(),
                is_active: true,
                is_minimized: false,
            }],
            is_active: true,
            aumid: "www.example.com-1234abcd_xyz!App".to_string(),
            is_pwa: true,
            has_pkg_aumid: false,
        }];

        let unpinned = merge_pinned_and_running(&[], &running);
        assert_eq!(unpinned.len(), 1);
        assert_eq!(
            unpinned[0].icon_path,
            "shell:AppsFolder\\www.example.com-1234abcd_xyz!App"
        );
        assert_eq!(
            unpinned[0].icon_key,
            "run:pwa:www.example.com-1234abcd_xyz!app"
        );

        let pinned = vec![PinnedDockApp {
            name: "Example".to_string(),
            target_path: "shell:AppsFolder\\www.example.com-1234abcd_xyz!App".to_string(),
            resolved_exe: String::new(),
            args: String::new(),
            icon_path: "shell:AppsFolder\\www.example.com-1234abcd_xyz!App".to_string(),
            icon_index: 0,
        }];
        let merged = merge_pinned_and_running(&pinned, &running);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].kind, DockItemKind::Pinned);
        assert_eq!(merged[0].hwnds, vec![618]);
    }

    #[test]
    fn test_add_pinned_app_from_running_allows_appsfolder() {
        let test_path = std::env::temp_dir().join("test_notdynamicisland_pin_appsfolder.json");
        let _ = fs::remove_file(&test_path);

        let mut cfg = DockConfig::default();
        cfg.config_path = test_path.clone();

        let target = "shell:AppsFolder\\SampleVendor.PhotoViewer_12345!App";
        assert!(cfg.add_pinned_app_from_running(target, "Photo Viewer"));
        assert_eq!(cfg.pinned_apps.len(), 1);
        assert_eq!(cfg.pinned_apps[0].name, "Photo Viewer");
        assert_eq!(cfg.pinned_apps[0].target_path, target);
        assert_eq!(cfg.pinned_apps[0].icon_path, target);

        // Second identical pin must be deduplicated
        assert!(!cfg.add_pinned_app_from_running(target, "Photo Viewer"));
        assert_eq!(cfg.pinned_apps.len(), 1);

        let _ = fs::remove_file(&test_path);
    }
}
