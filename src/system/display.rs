//! Multi-Monitor Management with dynamic enumeration and persistent targeting
//! Supports arbitrary number of displays (1, 2, 3, 4+) and Follow Cursor mode

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW,
    HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, PostMessageW};

pub const WM_APP_DISPLAY_CURSOR_MOVED: u32 = crate::platform::messages::WM_APP_DISPLAY_CURSOR_MOVED;

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static MONITOR_THREAD_RUNNING: AtomicBool = AtomicBool::new(false);
static CURSOR_FOLLOW_ENABLED: AtomicBool = AtomicBool::new(false);
static TRANSITION_PENDING: AtomicBool = AtomicBool::new(false);
static CURRENT_MON_LEFT: AtomicI32 = AtomicI32::new(i32::MIN);
static CURRENT_MON_TOP: AtomicI32 = AtomicI32::new(i32::MIN);
static CURRENT_MON_RIGHT: AtomicI32 = AtomicI32::new(i32::MAX);
static CURRENT_MON_BOTTOM: AtomicI32 = AtomicI32::new(i32::MAX);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayTarget {
    FollowCursor,
    Specific(usize), // 1-based monitor index: 1, 2, 3...
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiScalePref {
    Auto,
    Fixed(u32), // percentage, e.g. 100, 125, 150, 175, 200
}

impl UiScalePref {
    fn file_path() -> PathBuf {
        let app_data = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        let dir = app_data.join("NotDynamicIsland");
        let _ = fs::create_dir_all(&dir);
        dir.join("ui_scale.txt")
    }

    pub fn load() -> Self {
        let content = fs::read_to_string(Self::file_path()).ok();
        Self::parse(content.as_deref())
    }

    pub fn parse(raw: Option<&str>) -> Self {
        if let Some(txt) = raw {
            let t = txt.trim();
            if t.eq_ignore_ascii_case("auto") || t.is_empty() {
                return Self::Auto;
            }
            if let Ok(pct) = t.trim_end_matches('%').trim().parse::<u32>() {
                if (75..=250).contains(&pct) {
                    return Self::Fixed(pct);
                }
            }
        }
        Self::Auto
    }

    pub fn save(self) {
        let val = match self {
            Self::Auto => "auto".to_string(),
            Self::Fixed(pct) => pct.to_string(),
        };
        let _ = fs::write(Self::file_path(), val);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    pub hmonitor: isize,
    pub index: usize,
    pub is_primary: bool,
    pub rect: RECT,
    pub work_rect: RECT,
    pub dpi: u32,
    pub name: String,
}

pub fn get_dpi_for_monitor(hmon: HMONITOR) -> u32 {
    if hmon.is_invalid() {
        return 96;
    }
    let mut dx = 96u32;
    let mut dy = 96u32;
    unsafe {
        if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx >= 72 {
            return dx.clamp(72, 480);
        }
    }
    96
}

#[allow(dead_code)]
pub fn get_dpi_for_window(hwnd: HWND) -> u32 {
    if hwnd.is_invalid() {
        return 96;
    }
    unsafe {
        let d = GetDpiForWindow(hwnd);
        if d >= 72 {
            return d.clamp(72, 480);
        }
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        get_dpi_for_monitor(hmon)
    }
}

pub fn get_monitor_for_point(pt: POINT) -> MonitorInfo {
    unsafe {
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !hmon.is_invalid() {
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            // SAFETY: `mi.monitorInfo.cbSize` is set to `size_of::<MONITORINFOEXW>()` so passing
            // the full `MONITORINFOEXW` pointer matches the writable buffer provenance.
            if GetMonitorInfoW(hmon, &mut mi as *mut MONITORINFOEXW as *mut _).as_bool() {
                let dpi = get_dpi_for_monitor(hmon);
                return MonitorInfo {
                    hmonitor: hmon.0 as isize,
                    index: 1,
                    is_primary: (mi.monitorInfo.dwFlags & 1) != 0,
                    rect: mi.monitorInfo.rcMonitor,
                    work_rect: mi.monitorInfo.rcWork,
                    dpi,
                    name: String::new(),
                };
            }
        }
    }
    MonitorInfo {
        hmonitor: 0,
        index: 1,
        is_primary: true,
        rect: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        work_rect: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        },
        dpi: 96,
        name: "Display 1".to_string(),
    }
}

pub fn effective_scale_for_monitor(mon: &MonitorInfo, pref: UiScalePref) -> f32 {
    match pref {
        UiScalePref::Fixed(pct) => (pct as f32 / 100.0).clamp(0.75, 2.5),
        UiScalePref::Auto => {
            if mon.dpi > 96 {
                (mon.dpi as f32 / 96.0).clamp(1.0, 2.5)
            } else {
                // High-resolution monitors running at unscaled 100% OS DPI (e.g. 2560x1440 @ 100% or 4K @ 100%)
                // still render the 96-DPI 256x32px notch noticeably smaller; adapt proportionally.
                let min_dim = (mon.rect.right - mon.rect.left).min(mon.rect.bottom - mon.rect.top);
                if min_dim >= 2000 {
                    1.50
                } else if min_dim >= 1400 {
                    1.20
                } else {
                    1.0
                }
            }
        }
    }
}

#[allow(dead_code)]
pub fn effective_scale_for_dpi(dpi: u32, mon_rect: RECT, pref: UiScalePref) -> f32 {
    let mon = MonitorInfo {
        hmonitor: 0,
        index: 1,
        is_primary: true,
        rect: mon_rect,
        work_rect: mon_rect,
        dpi,
        name: String::new(),
    };
    effective_scale_for_monitor(&mon, pref)
}

pub fn get_scale_for_point(pt: POINT, pref: UiScalePref) -> f32 {
    let mon = get_monitor_for_point(pt);
    effective_scale_for_monitor(&mon, pref)
}

/// Normalizes truncated Windows integer refresh rates (e.g. 59.94Hz reported as 59,
/// 119.88Hz as 119, 143.98Hz as 143, 179.8Hz as 179, 239.76Hz as 239) so frame pacing
/// never runs slightly slower than VSync and beat-stutters.
pub fn normalize_display_hz(raw_hz: u32) -> u32 {
    let normalized = match raw_hz {
        0 => 60,
        59 => 60,
        119 => 120,
        143 => 144,
        164 => 165,
        179 => 180,
        239 => 240,
        299 => 300,
        359 => 360,
        other => other,
    };
    normalized.clamp(60, 360)
}

/// Queries the primary display refresh rate in Hz (e.g. 60, 120, 144, 180, 240). Defaults to 60 if unavailable.
pub fn get_primary_refresh_rate() -> u32 {
    unsafe {
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm).as_bool()
            && dm.dmDisplayFrequency >= 30
        {
            return normalize_display_hz(dm.dmDisplayFrequency);
        }
        60
    }
}

/// Queries the display refresh rate in Hz for a specific HWND's current monitor (e.g. 60, 120, 144, 180, 240).
/// Correctly adapts across multi-monitor setups (e.g. one 60Hz, one 180Hz) and arbitrary open-source user hardware.
pub fn get_monitor_refresh_rate_for_window(hwnd: HWND) -> u32 {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if !hmon.is_invalid() {
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(hmon, &mut mi as *mut _ as *mut _).as_bool() {
                let mut dm = DEVMODEW {
                    dmSize: std::mem::size_of::<DEVMODEW>() as u16,
                    ..Default::default()
                };
                let dev_name = windows::core::PCWSTR(mi.szDevice.as_ptr());
                if EnumDisplaySettingsW(dev_name, ENUM_CURRENT_SETTINGS, &mut dm).as_bool()
                    && dm.dmDisplayFrequency >= 30
                {
                    return normalize_display_hz(dm.dmDisplayFrequency);
                }
            }
        }
        get_primary_refresh_rate()
    }
}

/// Maps monitor refresh rate in Hz to optimal animation timer tick interval in milliseconds.
/// Uses sub-frame oversampling cadence to guarantee DWM VSync deadlines are never starved:
/// - 60Hz displays (16.67ms VSync): 8ms tick (~125Hz) guarantees locked 60.0 FPS with 0 dropped frames.
/// - 75Hz displays (13.33ms VSync): 7ms tick (~142Hz).
/// - 90Hz / 100Hz displays (11.11ms / 10.0ms VSync): 6ms tick (~166Hz).
/// - 120Hz / 144Hz displays (8.33ms / 6.94ms VSync): 5ms tick (~200Hz).
/// - 165Hz / 180Hz displays (6.06ms / 5.55ms VSync): 4ms tick (~250Hz).
/// - 240Hz+ displays (<=4.16ms VSync): 3ms tick (~333Hz).
#[allow(dead_code)]
pub fn hz_to_interval(hz: u32) -> u32 {
    match hz {
        0..=70 => 8,
        71..=85 => 7,
        86..=110 => 6,
        111..=155 => 5,
        156..=200 => 4,
        _ => 3,
    }
}

#[allow(dead_code)]
pub fn get_optimal_animation_interval_for_window(hwnd: HWND) -> u32 {
    let hz = get_monitor_refresh_rate_for_window(hwnd);
    hz_to_interval(hz)
}

/// Computes optimal animation timer tick interval in milliseconds for the primary display.
#[allow(dead_code)]
pub fn get_optimal_animation_interval_ms() -> u32 {
    let hz = get_primary_refresh_rate();
    hz_to_interval(hz)
}

pub struct DisplayManager {
    pub monitors: Vec<MonitorInfo>,
    pub target: DisplayTarget,
    pub active_index: usize,
    file_path: PathBuf,
}

impl DisplayManager {
    pub fn new() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let exe_file = exe_dir.join("display.json");

        let file_path = if exe_file.exists() {
            exe_file
        } else {
            crate::platform::paths::app_data_dir().join("display.json")
        };

        let mut dm = Self {
            monitors: Vec::new(),
            target: DisplayTarget::FollowCursor,
            active_index: 1,
            file_path,
        };
        dm.refresh();
        dm.load();
        dm
    }

    pub fn refresh(&mut self) {
        self.monitors = enumerate_monitors();
        if self.monitors.is_empty() {
            // Absolute fallback if no monitors returned
            self.monitors.push(MonitorInfo {
                hmonitor: 0,
                index: 1,
                is_primary: true,
                rect: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                work_rect: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                },
                dpi: 96,
                name: "Display 1 (Primary)".to_string(),
            });
        }
    }

    pub fn set_target(&mut self, target: DisplayTarget) {
        self.target = target;
        self.save();
    }

    pub fn get_target_monitor(&mut self, cursor_pt: Option<POINT>) -> Option<MonitorInfo> {
        if self.monitors.is_empty() {
            self.refresh();
        }

        let chosen = match self.target {
            DisplayTarget::Specific(target_idx) => {
                if let Some(mon) = self.monitors.iter().find(|m| m.index == target_idx) {
                    mon
                } else if let Some(primary) = self.monitors.iter().find(|m| m.is_primary) {
                    primary
                } else {
                    &self.monitors[0]
                }
            }
            DisplayTarget::FollowCursor => {
                let mut matched_idx: Option<usize> = None;
                if let Some(pt) = cursor_pt {
                    unsafe {
                        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
                        matched_idx = self.monitors.iter().position(|m| {
                            m.hmonitor == hmon.0 as isize
                                || (pt.x >= m.rect.left
                                    && pt.x < m.rect.right
                                    && pt.y >= m.rect.top
                                    && pt.y < m.rect.bottom)
                        });
                    }
                }
                if matched_idx.is_none() && cursor_pt.is_some() {
                    self.refresh();
                    if let Some(pt) = cursor_pt {
                        unsafe {
                            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
                            matched_idx = self.monitors.iter().position(|m| {
                                m.hmonitor == hmon.0 as isize
                                    || (pt.x >= m.rect.left
                                        && pt.x < m.rect.right
                                        && pt.y >= m.rect.top
                                        && pt.y < m.rect.bottom)
                            });
                        }
                    }
                }
                if let Some(idx) = matched_idx {
                    &self.monitors[idx]
                } else if let Some(primary) = self.monitors.iter().find(|m| m.is_primary) {
                    primary
                } else {
                    &self.monitors[0]
                }
            }
        };

        self.active_index = chosen.index;
        let r = chosen.rect;
        CURRENT_MON_LEFT.store(r.left, Ordering::SeqCst);
        CURRENT_MON_TOP.store(r.top, Ordering::SeqCst);
        CURRENT_MON_RIGHT.store(r.right, Ordering::SeqCst);
        CURRENT_MON_BOTTOM.store(r.bottom, Ordering::SeqCst);

        Some(chosen.clone())
    }

    #[allow(dead_code)]
    pub fn get_target_rect(&mut self, cursor_pt: Option<POINT>) -> Option<RECT> {
        self.get_target_monitor(cursor_pt).map(|m| m.rect)
    }

    pub fn load(&mut self) {
        if self.file_path.exists() {
            if let Ok(content) = fs::read_to_string(&self.file_path) {
                if let Some(val) = extract_json_target(&content) {
                    self.target = if val == 0 {
                        DisplayTarget::FollowCursor
                    } else {
                        DisplayTarget::Specific(val)
                    };
                }
            }
        }
    }

    pub fn save(&self) {
        if let Some(parent) = self.file_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let code = match self.target {
            DisplayTarget::FollowCursor => 0,
            DisplayTarget::Specific(idx) => idx,
        };
        let out = format!("{{\"target\":{}}}\n", code);
        let _ = fs::write(&self.file_path, out);
    }
}

pub fn clear_transition_pending() {
    TRANSITION_PENDING.store(false, Ordering::SeqCst);
}

pub fn update_display_hook(hwnd: HWND, enable_follow: bool) {
    CURSOR_FOLLOW_ENABLED.store(enable_follow, Ordering::SeqCst);
    TARGET_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    TRANSITION_PENDING.store(false, Ordering::SeqCst);

    if enable_follow {
        if !MONITOR_THREAD_RUNNING.swap(true, Ordering::SeqCst) {
            std::thread::spawn(|| {
                while MONITOR_THREAD_RUNNING.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    if !CURSOR_FOLLOW_ENABLED.load(Ordering::Relaxed) {
                        continue;
                    }
                    let mut pt = POINT::default();
                    if unsafe { GetCursorPos(&mut pt).is_ok() } {
                        let px = pt.x;
                        let py = pt.y;

                        let left = CURRENT_MON_LEFT.load(Ordering::Relaxed);
                        let top = CURRENT_MON_TOP.load(Ordering::Relaxed);
                        let right = CURRENT_MON_RIGHT.load(Ordering::Relaxed);
                        let bottom = CURRENT_MON_BOTTOM.load(Ordering::Relaxed);

                        if (px < left || px >= right || py < top || py >= bottom)
                            && !TRANSITION_PENDING.swap(true, Ordering::SeqCst)
                        {
                            let target = TARGET_HWND.load(Ordering::Relaxed);
                            if target != 0 {
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(target as *mut _),
                                        WM_APP_DISPLAY_CURSOR_MOVED,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                    }
                }
            });
        }
    } else {
        CURSOR_FOLLOW_ENABLED.store(false, Ordering::SeqCst);
        MONITOR_THREAD_RUNNING.store(false, Ordering::SeqCst);
    }
}

fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();

    unsafe extern "system" fn enum_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = unsafe { &mut *(lparam.0 as *mut Vec<MonitorInfo>) };
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

        // SAFETY: `mi.monitorInfo.cbSize` is `size_of::<MONITORINFOEXW>()`, so pass the full struct pointer.
        if unsafe { GetMonitorInfoW(hmonitor, &mut mi as *mut MONITORINFOEXW as *mut _).as_bool() }
        {
            let is_primary = (mi.monitorInfo.dwFlags & 1) != 0;
            let r = mi.monitorInfo.rcMonitor;
            let work_rect = mi.monitorInfo.rcWork;
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            let dpi = get_dpi_for_monitor(hmonitor);
            let idx = list.len() + 1;

            let name = if is_primary {
                format!("Display {} (Primary - {}×{})", idx, w, h)
            } else {
                format!("Display {} ({}×{})", idx, w, h)
            };

            list.push(MonitorInfo {
                hmonitor: hmonitor.0 as isize,
                index: idx,
                is_primary,
                rect: r,
                work_rect,
                dpi,
                name,
            });
        }
        BOOL(1)
    }

    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }

    monitors
}

fn extract_json_target(content: &str) -> Option<usize> {
    let key = "\"target\":";
    let start = content.find(key)? + key.len();
    let sub = &content[start..];
    let end = sub.find([',', '}', '\n', '\r'])?;
    sub[..end].trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_display_manager_enumeration_and_naming() {
        let dm = DisplayManager::new();
        assert!(!dm.monitors.is_empty(), "Must detect at least one display");
        for (i, m) in dm.monitors.iter().enumerate() {
            assert_eq!(m.index, i + 1);
            assert!(m.name.starts_with("Display "));
            assert!(m.rect.right > m.rect.left);
            assert!(m.rect.bottom > m.rect.top);
        }
    }

    #[test]
    fn test_display_target_save_and_load_roundtrip() {
        let test_path = std::env::temp_dir().join("test_notdynamicisland_display.json");
        let _ = fs::remove_file(&test_path);

        let dm = DisplayManager {
            monitors: vec![
                MonitorInfo {
                    hmonitor: 100,
                    index: 1,
                    is_primary: true,
                    rect: RECT {
                        left: 0,
                        top: 0,
                        right: 1920,
                        bottom: 1080,
                    },
                    work_rect: RECT {
                        left: 0,
                        top: 0,
                        right: 1920,
                        bottom: 1040,
                    },
                    dpi: 96,
                    name: "Display 1 (Primary - 1920×1080)".to_string(),
                },
                MonitorInfo {
                    hmonitor: 200,
                    index: 2,
                    is_primary: false,
                    rect: RECT {
                        left: 1920,
                        top: 0,
                        right: 3840,
                        bottom: 1080,
                    },
                    work_rect: RECT {
                        left: 1920,
                        top: 0,
                        right: 3840,
                        bottom: 1040,
                    },
                    dpi: 96,
                    name: "Display 2 (1920×1080)".to_string(),
                },
            ],
            target: DisplayTarget::Specific(2),
            active_index: 2,
            file_path: test_path.clone(),
        };

        dm.save();

        let mut loaded_dm = DisplayManager {
            monitors: dm.monitors.clone(),
            target: DisplayTarget::FollowCursor,
            active_index: 1,
            file_path: test_path.clone(),
        };
        loaded_dm.load();
        assert_eq!(loaded_dm.target, DisplayTarget::Specific(2));

        let _ = fs::remove_file(&test_path);
    }

    #[test]
    fn test_transition_pending_flag() {
        clear_transition_pending();
        assert!(!TRANSITION_PENDING.load(Ordering::SeqCst));
        assert!(!TRANSITION_PENDING.swap(true, Ordering::SeqCst));
        assert!(TRANSITION_PENDING.load(Ordering::SeqCst));
        // Next swap must return true (meaning already in flight)
        assert!(TRANSITION_PENDING.swap(true, Ordering::SeqCst));
        clear_transition_pending();
        assert!(!TRANSITION_PENDING.load(Ordering::SeqCst));
    }

    #[test]
    fn test_follow_cursor_target_rect_matching() {
        let mut dm = DisplayManager {
            monitors: vec![
                MonitorInfo {
                    hmonitor: 100,
                    index: 1,
                    is_primary: true,
                    rect: RECT {
                        left: 0,
                        top: 0,
                        right: 1536,
                        bottom: 960,
                    },
                    work_rect: RECT {
                        left: 0,
                        top: 0,
                        right: 1536,
                        bottom: 912,
                    },
                    dpi: 120,
                    name: "Display 1 (Primary - 1536×960)".to_string(),
                },
                MonitorInfo {
                    hmonitor: 200,
                    index: 2,
                    is_primary: false,
                    rect: RECT {
                        left: -1920,
                        top: 113,
                        right: 0,
                        bottom: 1193,
                    },
                    work_rect: RECT {
                        left: -1920,
                        top: 113,
                        right: 0,
                        bottom: 1145,
                    },
                    dpi: 96,
                    name: "Display 2 (1920×1080)".to_string(),
                },
            ],
            target: DisplayTarget::FollowCursor,
            active_index: 1,
            file_path: PathBuf::from("dummy.json"),
        };

        // Point inside monitor 2
        let pt2 = POINT { x: -500, y: 500 };
        let m2 = dm.get_target_monitor(Some(pt2)).unwrap();
        assert_eq!(m2.rect.left, -1920);
        assert_eq!(m2.work_rect.bottom, 1145);
        assert_eq!(dm.active_index, 2);

        // Point inside monitor 1
        let pt1 = POINT { x: 500, y: 500 };
        let r1 = dm.get_target_rect(Some(pt1)).unwrap();
        assert_eq!(r1.left, 0);
        assert_eq!(dm.active_index, 1);
    }

    #[test]
    fn test_optimal_animation_intervals() {
        assert_eq!(hz_to_interval(59), 8);
        assert_eq!(hz_to_interval(60), 8);
        assert_eq!(hz_to_interval(75), 7);
        assert_eq!(hz_to_interval(90), 6);
        assert_eq!(hz_to_interval(100), 6);
        assert_eq!(hz_to_interval(120), 5);
        assert_eq!(hz_to_interval(144), 5);
        assert_eq!(hz_to_interval(165), 4);
        assert_eq!(hz_to_interval(180), 4);
        assert_eq!(hz_to_interval(240), 3);
        assert_eq!(hz_to_interval(360), 3);
    }

    #[test]
    fn test_effective_scale_for_monitors_and_override() {
        let mk = |w: i32, h: i32, dpi: u32| MonitorInfo {
            hmonitor: 1,
            index: 1,
            is_primary: true,
            rect: RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            work_rect: RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h - 40,
            },
            dpi,
            name: String::new(),
        };

        assert!(
            (effective_scale_for_monitor(&mk(1920, 1080, 96), UiScalePref::Auto) - 1.0).abs()
                < 0.01
        );
        assert!(
            (effective_scale_for_monitor(&mk(1920, 1080, 120), UiScalePref::Auto) - 1.25).abs()
                < 0.01
        );
        assert!(
            (effective_scale_for_monitor(&mk(2560, 1440, 96), UiScalePref::Auto) - 1.20).abs()
                < 0.01
        );
        assert!(
            (effective_scale_for_monitor(&mk(2560, 1440, 120), UiScalePref::Auto) - 1.25).abs()
                < 0.01
        );
        assert!(
            (effective_scale_for_monitor(&mk(2560, 1440, 144), UiScalePref::Auto) - 1.50).abs()
                < 0.01
        );
        assert!(
            (effective_scale_for_monitor(&mk(3840, 2160, 192), UiScalePref::Auto) - 2.00).abs()
                < 0.01
        );
        assert!(
            (effective_scale_for_monitor(&mk(3840, 2160, 96), UiScalePref::Auto) - 1.50).abs()
                < 0.01
        );
        assert!(
            (effective_scale_for_monitor(&mk(2560, 1440, 144), UiScalePref::Fixed(100)) - 1.00)
                .abs()
                < 0.01
        );
        assert!(
            (effective_scale_for_monitor(&mk(1920, 1080, 96), UiScalePref::Fixed(150)) - 1.50)
                .abs()
                < 0.01
        );
        assert_eq!(UiScalePref::parse(Some("auto")), UiScalePref::Auto);
        assert_eq!(UiScalePref::parse(Some("125%")), UiScalePref::Fixed(125));
    }

    #[test]
    fn test_normalize_display_hz() {
        assert_eq!(normalize_display_hz(0), 60);
        assert_eq!(normalize_display_hz(30), 60);
        assert_eq!(normalize_display_hz(59), 60);
        assert_eq!(normalize_display_hz(60), 60);
        assert_eq!(normalize_display_hz(119), 120);
        assert_eq!(normalize_display_hz(143), 144);
        assert_eq!(normalize_display_hz(164), 165);
        assert_eq!(normalize_display_hz(179), 180);
        assert_eq!(normalize_display_hz(239), 240);
        assert_eq!(normalize_display_hz(299), 300);
        assert_eq!(normalize_display_hz(359), 360);
        assert_eq!(normalize_display_hz(480), 360);
    }
}
