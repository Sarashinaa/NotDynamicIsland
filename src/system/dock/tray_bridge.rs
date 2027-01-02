//! System Tray overflow bridge, localized UIA matcher, and Touch Keyboard toggle.
use super::*;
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
pub(super) struct OverflowDpiAnchorState {
    expected_remap: Option<(i32, i32, i32, i32)>,
}

pub(super) fn sync_overflow_child_bridges(ov: HWND) {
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

pub(super) fn align_overflow_window_to_anchor(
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
                let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO {
                    cbSize: size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32,
                    ..Default::default()
                };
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

pub(super) struct ComThreadGuard(bool);

impl ComThreadGuard {
    pub(super) fn init() -> Self {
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

pub(super) enum TrayChevronProbe {
    Present,
    ConfirmedAbsent,
    Unknown,
}

pub(super) fn monotonic_ms() -> u64 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

pub fn tray_has_hidden_icons() -> bool {
    TRAY_HAS_HIDDEN_ICONS.load(Ordering::Acquire)
}

pub(super) struct ProbeInFlightGuard;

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

pub(super) fn push_unique_lower(names: &mut Vec<String>, raw: &str) {
    let norm = raw.trim().to_lowercase();
    if !norm.is_empty() && !names.iter().any(|n| n == &norm) {
        names.push(norm);
    }
}

pub(super) fn resolve_system_tray_resource_names(
    resource_key: &str,
    fallbacks: &[&str],
) -> Vec<String> {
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
                        let uri_w: Vec<u16> =
                            uri.encode_utf16().chain(std::iter::once(0)).collect();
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

pub(super) fn resolve_localized_chevron_names() -> &'static [String] {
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

pub(super) fn resolve_localized_touch_keyboard_names() -> &'static [String] {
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

pub(super) fn probe_tray_chevron(tb: HWND, uia: Option<&IUIAutomation>) -> TrayChevronProbe {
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
        FindWindowExW(tb, HWND::default(), w!("TrayNotifyWnd"), PCWSTR::null()).unwrap_or_default()
    };
    if tray_notify != HWND::default() {
        let btn = unsafe {
            FindWindowExW(tray_notify, HWND::default(), w!("Button"), PCWSTR::null())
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
        let tb_for_mask = if hidden_mode {
            find_taskbar_hwnd()
        } else {
            None
        };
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

pub(super) const CLSID_UI_HOST_NO_LAUNCH: windows::core::GUID =
    windows::core::GUID::from_u128(0x4ce576fa_83dc_4f88_951c_9d0782b4e376);
pub(super) const IID_ITIP_INVOCATION: windows::core::GUID =
    windows::core::GUID::from_u128(0x37c994e7_432b_4834_a2f7_dce1f13b834b);

#[repr(C)]
pub(super) struct ITipInvocationVtbl {
    _query_interface: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32,
    toggle: unsafe extern "system" fn(*mut core::ffi::c_void, HWND) -> windows::core::HRESULT,
}

pub(super) fn is_touch_keyboard_open() -> bool {
    unsafe {
        CoCreateInstance::<_, IFrameworkInputPane>(&FrameworkInputPane, None, CLSCTX_INPROC_SERVER)
            .and_then(|pane| pane.Location())
            .map(|rc| rc.right > rc.left && rc.bottom > rc.top)
            .unwrap_or(false)
    }
}

pub(super) fn wait_for_touch_keyboard_state(
    expected_open: bool,
    attempts: usize,
    step_ms: u64,
) -> bool {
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

pub(super) fn try_invoke_taskbar_touch_keyboard() -> bool {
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
            if let Ok(pat) =
                unsafe { el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) }
            {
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

pub(super) fn shell_open_target(target: &str, args: &str, verb: &str) {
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
