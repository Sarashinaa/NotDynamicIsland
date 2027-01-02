//! Single-pass EnumWindows scanner and bottom-edge obstruction detector.
use super::*;
// =========================================================================
// Single-Pass Window Enumeration + Obstruction Detection
// =========================================================================

pub(super) struct DockScanEntry {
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

pub(super) struct DockScanState {
    exclude_hwnds: Vec<isize>,
    fg_hwnd: isize,
    mon_rect: RECT,
    trigger_y: i32,
    check_obstruction: bool,
    obstructed: bool,
    entries: Vec<DockScanEntry>,
}

pub(super) fn query_window_aumid(hwnd: HWND) -> String {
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
